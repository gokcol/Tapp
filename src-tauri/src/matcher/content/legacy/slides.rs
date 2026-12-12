//! MS-PPT persist directory and slide text. Resolve the current presentation,
//! not every historical edit, master and notes page in the compound file.
use super::{append, number, short, slice, stream, Compound, Parsed, BAD, LIMIT};
use crate::{
    document::check,
    matcher::content::{Document, MAX_FILE, MAX_TEXT},
};
use encoding_rs::UTF_16LE;
use std::{collections::HashMap, sync::atomic::AtomicBool};

struct Record<'a> {
    kind: u16,
    instance: u16,
    body: &'a [u8],
}

fn take<'a>(data: &mut &'a [u8]) -> Parsed<Record<'a>> {
    let instance = short(data, 0)? >> 4;
    let kind = short(data, 2)?;
    let size = number(data, 4)?;
    let body = slice(data, 8, size)?;
    *data = &data[8 + size..];
    Ok(Record {
        kind,
        instance,
        body,
    })
}

fn at(data: &[u8], offset: usize, kind: u16) -> Parsed<&[u8]> {
    let record = take(&mut data.get(offset..).ok_or(BAD)?)?;
    if record.kind != kind {
        return Err(BAD);
    }
    Ok(record.body)
}

// The latest edit overrides older entries for the same persist ID. Bound
// cumulative work even if a malformed edit chain shares directory offsets.
fn directory(data: &[u8], mut offset: usize, cancel: &AtomicBool) -> Parsed<HashMap<usize, usize>> {
    let mut offsets = HashMap::new();
    let mut remaining = 100_000usize;
    for _ in 0..2048 {
        check(cancel)?;
        let edit = at(data, offset, 4085)?;
        let mut entries = at(data, number(edit, 12)?, 6002)?;
        while !entries.is_empty() {
            check(cancel)?;
            let header = number(entries, 0)?;
            let count = header >> 20;
            let first = header & 0xfffff;
            if count == 0 {
                return Err(BAD);
            }
            remaining = remaining.checked_sub(count).ok_or(LIMIT)?;
            let bytes = slice(entries, 4, count * 4)?;
            for i in 0..count {
                offsets.entry(first + i).or_insert(number(bytes, i * 4)?);
            }
            entries = &entries[4 + count * 4..];
        }
        let previous = number(edit, 8)?;
        if previous == 0 {
            return Ok(offsets);
        }
        if previous >= offset {
            return Err(BAD);
        }
        offset = previous;
    }
    Err(LIMIT)
}

pub(super) fn presentation(file: &mut Compound, cancel: &AtomicBool) -> Parsed<Document> {
    let user = stream(file, "Current User", 65536, cancel)?;
    let current = at(&user, 0, 4086)?;
    match number(current, 4)? {
        0xf3d1c4df => return Err("encrypted"),
        0xe391c05f => (),
        _ => return Err(BAD),
    }
    let edit = number(current, 8)?;
    let data = stream(file, "PowerPoint Document", MAX_FILE, cancel)?;
    let doc_id = number(at(&data, edit, 4085)?, 16)?;
    let offsets = directory(&data, edit, cancel)?;
    let mut document = at(&data, *offsets.get(&doc_id).ok_or(BAD)?, 1000)?;
    let mut doc = Document::empty();
    doc.locations.slides = true;
    let mut remaining = data.len();
    while !document.is_empty() {
        check(cancel)?;
        let record = take(&mut document)?;
        // SlideListWithText instances 1 and 2 list masters and notes.
        if record.kind != 4080 || record.instance != 0 {
            continue;
        }
        let mut list = record.body;
        while !list.is_empty() {
            check(cancel)?;
            let item = take(&mut list)?;
            if item.kind == 1011 {
                if doc.locations.page_starts.len() >= 2000 {
                    return Err(LIMIT);
                }
                doc.locations.page_starts.push(doc.text.len());
                let id = number(item.body, 0)?;
                let slide = at(&data, *offsets.get(&id).ok_or(BAD)?, 1006)?;
                remaining = remaining.checked_sub(slide.len()).ok_or(LIMIT)?;
                shapes(slide, &mut doc.text, cancel, 0)?;
            } else if !doc.locations.page_starts.is_empty() {
                item.text(&mut doc.text, cancel)?;
            }
        }
    }
    Ok(doc)
}

fn shapes(mut data: &[u8], out: &mut String, cancel: &AtomicBool, depth: u8) -> Parsed<()> {
    if depth > 32 {
        return Err(LIMIT);
    }
    while !data.is_empty() {
        check(cancel)?;
        let item = take(&mut data)?;
        // Drawing, OfficeArt drawing/group/shape containers, client textbox.
        match item.kind {
            1036 | 0xf002..=0xf004 | 0xf00d => shapes(item.body, out, cancel, depth + 1)?,
            _ => item.text(out, cancel)?,
        }
    }
    Ok(())
}

impl Record<'_> {
    fn text(&self, out: &mut String, cancel: &AtomicBool) -> Parsed<()> {
        match self.kind {
            4000 => append(out, self.body, UTF_16LE, cancel)?,
            // TextBytesAtom stores just the low byte of each UTF-16 unit.
            4008 => {
                for bytes in self.body.chunks(8192) {
                    check(cancel)?;
                    for &byte in bytes {
                        let c = match byte {
                            b'\r' | 11 => '\n',
                            0 => continue,
                            _ => char::from(byte),
                        };
                        if out.len() + c.len_utf8() > MAX_TEXT {
                            return Err(LIMIT);
                        }
                        out.push(c);
                    }
                }
            }
            _ => return Ok(()),
        }
        if out.len() >= MAX_TEXT {
            return Err(LIMIT);
        }
        out.push('\n');
        Ok(())
    }
}

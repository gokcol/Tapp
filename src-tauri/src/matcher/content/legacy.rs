//! Read named streams in legacy compound files. Never open embedded objects,
//! follow links, run macros, or collect text by scanning arbitrary sectors.
use super::{markup, Document, MAX_FILE, MAX_TEXT};
use crate::document::check;
use encoding_rs::{DecoderResult, Encoding, UTF_16LE, UTF_8, WINDOWS_1252};
use std::{
    io::{Cursor, Read},
    sync::atomic::AtomicBool,
};

mod slides;
#[cfg(test)]
mod tests;

type Compound<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;
type Parsed<T> = Result<T, &'static str>;
const BAD: &str = "unreadable";
const LIMIT: &str = "too large";

pub(super) fn extract(data: &[u8], ext: &str, cancel: &AtomicBool) -> Parsed<Document> {
    check(cancel)?;
    if data.len() > MAX_FILE {
        return Err(LIMIT);
    }
    let mut file = Compound::open(Cursor::new(data)).map_err(|_| BAD)?;
    if file.is_stream("EncryptedPackage") || file.is_stream("EncryptedSummary") {
        return Err("encrypted");
    }
    let doc = match ext {
        "doc" => word(&mut file, cancel)?,
        "ppt" | "pps" => slides::presentation(&mut file, cancel)?,
        "msg" => message(&mut file, cancel)?,
        _ => return Err(BAD),
    };
    check(cancel)?;
    doc.finish()
}

fn stream(file: &mut Compound, name: &str, limit: usize, cancel: &AtomicBool) -> Parsed<Vec<u8>> {
    check(cancel)?;
    let mut input = file.open_stream(name).map_err(|_| BAD)?;
    if input.len() > limit as u64 {
        return Err(LIMIT);
    }
    let mut bytes = vec![0; input.len() as usize];
    for chunk in bytes.chunks_mut(256 * 1024) {
        check(cancel)?;
        input.read_exact(chunk).map_err(|_| BAD)?;
    }
    Ok(bytes)
}

fn slice(data: &[u8], start: usize, len: usize) -> Parsed<&[u8]> {
    data.get(start..).and_then(|s| s.get(..len)).ok_or(BAD)
}

fn short(data: &[u8], pos: usize) -> Parsed<u16> {
    Ok(u16::from_le_bytes(slice(data, pos, 2)?.try_into().unwrap()))
}

fn number(data: &[u8], pos: usize) -> Parsed<usize> {
    Ok(u32::from_le_bytes(slice(data, pos, 4)?.try_into().unwrap()) as usize)
}

// Decode into a bounded scratch buffer so a large UTF-16 property or piece
// never needs a second, unbounded UTF-8 allocation.
fn append(
    out: &mut String,
    mut data: &[u8],
    encoding: &'static Encoding,
    cancel: &AtomicBool,
) -> Parsed<()> {
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut buf = [0; 8192];
    let mut carriage_return = false;
    loop {
        check(cancel)?;
        let (status, read, written) =
            decoder.decode_to_utf8_without_replacement(data, &mut buf, true);
        if out.len() + written > MAX_TEXT {
            return Err(LIMIT);
        }
        for c in std::str::from_utf8(&buf[..written])
            .map_err(|_| BAD)?
            .chars()
        {
            match c {
                '\r' | '\u{b}' | '\u{c}' => out.push('\n'),
                '\n' if carriage_return => (),
                '\t' | '\n' => out.push(c),
                '\0' | '\u{feff}' => (),
                _ if c.is_control() => out.push(' '),
                _ => out.push(c),
            }
            carriage_return = c == '\r';
        }
        data = &data[read..];
        match status {
            DecoderResult::InputEmpty => return Ok(()),
            DecoderResult::Malformed(..) => return Err(BAD),
            DecoderResult::OutputFull => (),
        }
    }
}

// MS-DOC, FibRgLw97.ccpText and FibRgFcLcb97.fcClx. Only the main story
// belongs to the document body. Headers, comments and old saves can occupy
// adjacent ranges in the WordDocument stream.
fn word(file: &mut Compound, cancel: &AtomicBool) -> Parsed<Document> {
    let data = stream(file, "WordDocument", MAX_FILE, cancel)?;
    if short(&data, 0)? != 0xa5ec || short(&data, 2)? < 0xc1 {
        return Err(BAD);
    }
    let flags = short(&data, 10)?;
    if flags & 0x8100 != 0 {
        return Err("encrypted");
    }
    let chars = number(&data, 0x4c)?;
    if chars > MAX_TEXT {
        return Err(LIMIT);
    }
    let name = if flags & 0x200 == 0 {
        "0Table"
    } else {
        "1Table"
    };
    let table = stream(file, name, MAX_FILE - data.len(), cancel)?;
    let mut clx = slice(&table, number(&data, 0x1a2)?, number(&data, 0x1a6)?)?;
    // Optional formatting runs precede the piece table.
    while clx.first() == Some(&1) {
        check(cancel)?;
        clx = clx.get(3 + short(clx, 1)? as usize..).ok_or(BAD)?;
    }
    if clx.first() != Some(&2) {
        return Err(BAD);
    }
    let plc = slice(clx, 5, number(clx, 1)?)?;
    if plc.len() % 12 != 4 || number(plc, 0)? != 0 {
        return Err(BAD);
    }
    let count = plc.len() / 12;
    if count > 250_000 {
        return Err(LIMIT);
    }
    let mut doc = Document::empty();
    doc.locations.paragraphs = true;
    let mut start = 0;
    for i in 0..count {
        check(cancel)?;
        let end = number(plc, (i + 1) * 4)?.min(chars);
        if end <= start {
            return Err(BAD);
        }
        let fc = number(plc, (count + 1) * 4 + i * 8 + 2)?;
        let offset = fc & 0x3fff_ffff;
        let (at, width, enc) = if fc & 0x4000_0000 != 0 {
            (offset / 2, 1, WINDOWS_1252)
        } else {
            (offset, 2, UTF_16LE)
        };
        append(
            &mut doc.text,
            slice(&data, at, (end - start) * width)?,
            enc,
            cancel,
        )?;
        start = end;
        if end == chars {
            return Ok(doc);
        }
    }
    Err(BAD)
}

// MS-OXMSG messages store fixed-size properties in 16-byte entries after a
// 32-byte header. ANSI strings and binary HTML may use different code pages.
fn code_page(id: usize) -> Option<&'static Encoding> {
    match id {
        65001 => Some(UTF_8),
        1200 => Some(UTF_16LE),
        932 => Some(encoding_rs::SHIFT_JIS),
        936 => Some(encoding_rs::GBK),
        949 => Some(encoding_rs::EUC_KR),
        950 => Some(encoding_rs::BIG5),
        _ => Encoding::for_label(format!("windows-{id}").as_bytes()),
    }
}

fn message(file: &mut Compound, cancel: &AtomicBool) -> Parsed<Document> {
    let mut ansi = WINDOWS_1252;
    let mut internet = None;
    if file.is_stream("__properties_version1.0") {
        let props = stream(file, "__properties_version1.0", 1024 * 1024, cancel)?;
        for p in props.get(32..).ok_or(BAD)?.as_chunks::<16>().0 {
            match number(p, 0)? {
                0x3ffd0003 => ansi = code_page(number(p, 8)?).unwrap_or(ansi),
                0x3fde0003 => internet = code_page(number(p, 8)?),
                _ => (),
            }
        }
    }
    let mut doc = Document::empty();
    // An RTF-only message can still match by sender or subject. Exclude
    // incomplete reads from negative matches and flag them in the status.
    doc.locations.incomplete = file.is_stream("__substg1.0_10090102");
    // Subject, sender, SMTP/legacy addresses, recipients, plain or HTML body.
    // Only root properties are relevant. Never recurse through attachments.
    for id in [
        "0037", "0C1A", "5D01", "0C1F", "0E04", "0E03", "1000", "1013",
    ] {
        let mut text = String::new();
        for kind in ["001F", "001E", "0102"] {
            if kind == "0102" && id != "1013" {
                continue;
            }
            let name = format!("__substg1.0_{id}{kind}");
            if !file.is_stream(&name) {
                continue;
            }
            let bytes = stream(file, &name, MAX_FILE, cancel)?;
            let enc = match kind {
                "001F" => UTF_16LE,
                "001E" => ansi,
                _ => Encoding::for_bom(&bytes)
                    .map(|(e, _)| e)
                    .or(internet)
                    .unwrap_or_else(|| {
                        if std::str::from_utf8(&bytes).is_ok() {
                            UTF_8
                        } else {
                            ansi
                        }
                    }),
            };
            append(&mut text, &bytes, enc, cancel)?;
            if !text.trim().is_empty() {
                break;
            }
        }
        if text.trim().is_empty() {
            continue;
        }
        if id == "1013" {
            text = markup::extract(text.as_bytes(), "html", cancel)?.text;
        }
        if doc.text.len() + text.len() + 1 > MAX_TEXT {
            return Err(LIMIT);
        }
        doc.text.push_str(&text);
        doc.text.push('\n');
        if matches!(id, "1000" | "1013") {
            doc.locations.incomplete = false;
            break;
        }
    }
    Ok(doc)
}

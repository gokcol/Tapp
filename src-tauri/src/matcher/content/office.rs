use super::{
    markup::{append, xml},
    Document, MAX_TEXT,
};
use crate::document::{check, decode};
use quick_xml::events::{BytesStart, Event};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::atomic::AtomicBool,
};
use zip::ZipArchive;
type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

pub(super) fn archive(data: &[u8]) -> Result<Archive<'_>, &'static str> {
    if data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err("encrypted");
    }
    let zip = ZipArchive::new(Cursor::new(data)).map_err(|_| "unreadable")?;
    if zip.len() > 8192 {
        return Err("too large");
    }
    Ok(zip)
}

struct Parts<'a> {
    zip: Archive<'a>,
    cancel: &'a AtomicBool,
    remaining: usize,
}

impl Parts<'_> {
    fn read(
        &mut self,
        path: &str,
        visit: impl FnMut(Event<'_>) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let mut part = self.zip.by_name(path).map_err(|_| "unreadable")?;
        if part.size() > self.remaining.min(MAX_TEXT) as u64 {
            return Err("too large");
        }
        let mut bytes = Vec::new();
        let mut buf = [0; 32768];
        loop {
            check(self.cancel)?;
            let n = part.read(&mut buf).map_err(|_| "unreadable")?;
            if n == 0 {
                break;
            }
            self.remaining = self.remaining.checked_sub(n).ok_or("too large")?;
            if bytes.len() + n > MAX_TEXT {
                return Err("too large");
            }
            bytes.extend_from_slice(&buf[..n]);
        }
        if bytes.len() as u64 != part.size() {
            return Err("unreadable");
        }
        xml(&decode(&bytes, self.cancel)?, self.cancel, visit)
    }
}

fn attr(tag: &BytesStart<'_>, key: &str) -> Result<Option<String>, &'static str> {
    for a in tag.attributes() {
        let a = a.map_err(|_| "unreadable")?;
        if a.key.as_ref() == key || (key == "r:id" && a.key.as_ref().ends_with(":id")) {
            let s = &a.value;
            return Ok(Some(
                quick_xml::escape::unescape(s)
                    .map_err(|_| "unreadable")?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

pub(super) fn extract(
    data: &[u8],
    ext: &str,
    cancel: &AtomicBool,
) -> Result<Document, &'static str> {
    let mut parts = Parts {
        zip: archive(data)?,
        cancel,
        remaining: 64 * 1024 * 1024,
    };
    if matches!(ext, "pptx" | "ppsx") {
        powerpoint(&mut parts)
    } else {
        opendocument(&mut parts, ext)
    }
}

fn powerpoint(parts: &mut Parts) -> Result<Document, &'static str> {
    let mut doc = Document::empty();
    doc.locations.slides = true;
    // A reordered deck can start at slide17.xml. Ignore orphan slides,
    // notes and all external relationships.
    let mut order = Vec::new();
    let mut list = false;
    parts.read("ppt/presentation.xml", |event| {
        match event {
            Event::Start(tag) if tag.local_name().as_ref() == "sldIdLst" => list = true,
            Event::End(tag) if tag.local_name().as_ref() == "sldIdLst" => list = false,
            Event::Start(tag) if list && tag.local_name().as_ref() == "sldId" => {
                if order.len() >= 2000 {
                    return Err("too large");
                }
                order.push(attr(&tag, "r:id")?.ok_or("unreadable")?);
            }
            _ => (),
        }
        Ok(())
    })?;
    let mut targets = HashMap::new();
    parts.read("ppt/_rels/presentation.xml.rels", |event| {
        if let Event::Start(tag) = event {
            if tag.local_name().as_ref() == "Relationship"
                && attr(&tag, "TargetMode")?.as_deref() != Some("External")
            {
                let target = attr(&tag, "Target")?.ok_or("unreadable")?;
                let path = target.strip_prefix("/ppt/").unwrap_or(&target);
                if path.starts_with("slides/") && path.ends_with(".xml") && !path.contains("..") {
                    if targets.len() >= 8192 {
                        return Err("too large");
                    }
                    targets.insert(
                        attr(&tag, "Id")?.ok_or("unreadable")?,
                        format!("ppt/{path}"),
                    );
                }
            }
        }
        Ok(())
    })?;
    for id in order {
        doc.locations.page_starts.push(doc.text.len());
        let mut run = false;
        parts.read(targets.get(&id).ok_or("unreadable")?, |event| {
            match event {
                Event::Start(t) if t.local_name().as_ref() == "t" => run = true,
                Event::End(t) if t.local_name().as_ref() == "t" => run = false,
                Event::End(t) if matches!(t.local_name().as_ref(), "p" | "br") => {
                    doc.text.push('\n')
                }
                ev if run => append(&mut doc.text, ev)?,
                _ => (),
            }
            Ok(())
        })?;
        doc.text.push('\n');
    }
    doc.finish()
}

fn repeat(tag: &BytesStart<'_>, key: &str) -> Result<u32, &'static str> {
    attr(tag, key)?.map_or(Ok(1), |s| {
        s.parse().ok().filter(|n| *n > 0).ok_or("unreadable")
    })
}

fn opendocument(parts: &mut Parts, ext: &str) -> Result<Document, &'static str> {
    let mut doc = Document::empty();
    doc.locations.slides = ext == "odp";
    doc.locations.paragraphs = ext == "odt";
    let mut body = false;
    let mut para = false;
    let mut cell = String::new();
    let (mut row, mut col, mut rows, mut cols) = (0u32, 0u32, 1, 1);
    parts.read("content.xml", |event| {
        let out = if ext == "ods" {
            &mut cell
        } else {
            &mut doc.text
        };
        match event {
            Event::Start(tag) if tag.local_name().as_ref() == "body" => body = true,
            Event::End(tag) if tag.local_name().as_ref() == "body" => body = false,
            _ if !body => (),
            Event::Start(tag) => match tag.local_name().as_ref() {
                "p" | "h" => para = true,
                "line-break" | "ta" if para => out.push(' '),
                "s" if para => {
                    let n = repeat(&tag, "text:c")? as usize;
                    if out.len().saturating_add(n) > MAX_TEXT {
                        return Err("too large");
                    }
                    out.extend(std::iter::repeat_n(' ', n));
                }
                "page" if ext == "odp" => {
                    if doc.locations.page_starts.len() >= 2000 {
                        return Err("too large");
                    }
                    doc.locations.page_starts.push(out.len());
                }
                "table" if ext == "ods" => {
                    row = 0;
                    doc.sheet(&attr(&tag, "table:name")?.unwrap_or_else(|| "Sheet".into()))?;
                }
                "table-row" if ext == "ods" => {
                    col = 0;
                    rows = repeat(&tag, "table:number-rows-repeated")?;
                }
                "table-cell" | "covered-table-cell" if ext == "ods" => {
                    cell.clear();
                    cols = repeat(&tag, "table:number-columns-repeated")?;
                }
                _ => (),
            },
            Event::End(tag) => match tag.local_name().as_ref() {
                "p" | "h" => {
                    para = false;
                    out.push('\n');
                }
                "table-row" if ext == "ods" => row = row.checked_add(rows).ok_or("too large")?,
                "table-cell" | "covered-table-cell" if ext == "ods" => {
                    // Report the first coordinate of a repeated region.
                    doc.cell((row, col), cell.trim_end())?;
                    col = col.checked_add(cols).ok_or("too large")?;
                }
                _ => (),
            },
            ev if para => append(out, ev)?,
            _ => (),
        }
        Ok(())
    })?;
    doc.finish()
}

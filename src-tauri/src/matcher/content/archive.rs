//! One level of ZIP members, read in memory. No member is written, opened
//! as an OS path, passed to an external tool, or joined with another member.
use super::{office, supported, Document, Locations, MAX_FILE, MAX_TEXT};
use crate::document::check;
use std::{io::Read, path::Path, sync::atomic::AtomicBool};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Member {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub locations: Locations,
}

const MAX_DOCUMENTS: usize = 256;
const MAX_LOCATION_ITEMS: usize = 250_000;

pub(super) fn extract(data: &[u8], cancel: &AtomicBool) -> Result<Document, &'static str> {
    check(cancel)?;
    let mut archive = office::archive(data)?;
    let mut result = Document::empty();
    let mut budget = MAX_FILE;
    let mut location_budget = MAX_LOCATION_ITEMS;
    let mut remaining = MAX_DOCUMENTS;
    let mut buf = [0u8; 32768];
    for i in 0..archive.len() {
        check(cancel)?;
        let Ok(mut part) = archive.by_index(i) else {
            result.locations.incomplete = true;
            continue;
        };
        let Ok(raw) = part.name() else {
            continue;
        };
        let name = raw.as_ref();
        if !part.is_file()
            || part.is_symlink()
            || part.enclosed_name().is_none()
            || name.len() > 1024
            || name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name
                .split('/')
                .any(|s| s.starts_with('.') || s == "__MACOSX")
            || !supported(Path::new(name), false)
        {
            continue;
        }
        let ext = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "zip" {
            continue;
        }
        if remaining == 0 {
            result.locations.incomplete = true;
            break;
        }
        remaining -= 1;
        let name = name.to_owned();
        let read = || -> Result<Document, &'static str> {
            if part.encrypted() || part.size() > budget as u64 {
                return Err("too large");
            }
            let mut bytes = Vec::with_capacity((part.size() as usize).min(buf.len()));
            loop {
                check(cancel)?;
                let n = part.read(&mut buf).map_err(|_| "unreadable")?;
                if n == 0 {
                    break;
                }
                budget = budget.checked_sub(n).ok_or("too large")?;
                bytes.extend_from_slice(&buf[..n]);
            }
            if bytes.len() as u64 != part.size() {
                return Err("unreadable");
            }
            Document::decode(&bytes, &ext, "", cancel)
        };
        let doc = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
            Ok(Ok(doc)) => doc,
            Ok(Err("cancelled")) => return Err("cancelled"),
            Ok(Err("no text")) => continue,
            _ => {
                result.locations.incomplete = true;
                continue;
            }
        };
        let n = doc.locations.cells.len()
            + doc.locations.page_starts.len()
            + doc.locations.sheets.len();
        if result.text.len() + doc.text.len() + 1 > MAX_TEXT || n > location_budget {
            result.locations.incomplete = true;
            break;
        }
        location_budget -= n;
        if !result.text.is_empty() {
            result.text.push('\n');
        }
        let start = result.text.len();
        result.text.push_str(&doc.text);
        result.locations.incomplete |= doc.locations.incomplete;
        result.locations.members.push(Member {
            name,
            start,
            end: result.text.len(),
            locations: doc.locations,
        });
    }
    check(cancel)?;
    result.finish()
}

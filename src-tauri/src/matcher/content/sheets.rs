use super::{Document, MAX_TEXT};
use crate::document::check;
use calamine::{Data, DataRef, Reader, Xls, Xlsx};
use std::{io::Cursor, sync::atomic::AtomicBool};

pub(super) fn column(mut n: u32) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}

impl Document {
    pub(super) fn sheet(&mut self, name: &str) -> Result<(), &'static str> {
        if self.locations.sheets.len() >= 1024 || name.len() > 1024 {
            return Err("too large");
        }
        self.locations.sheets.push(name.to_owned());
        Ok(())
    }

    pub(super) fn cell(&mut self, (row, col): (u32, u32), value: &str) -> Result<(), &'static str> {
        if value.trim().is_empty() {
            return Ok(());
        }
        if self.text.len() + value.len() + 1 > MAX_TEXT || self.locations.cells.len() >= 250_000 {
            return Err("too large");
        }
        let sheet = self
            .locations
            .sheets
            .len()
            .checked_sub(1)
            .ok_or("unreadable")?;
        self.locations
            .cells
            .push([self.text.len() as u32, sheet as u32, row, col]);
        self.text.push_str(value);
        self.text.push('\n');
        Ok(())
    }
}

pub(super) fn excel(data: &[u8], ext: &str, cancel: &AtomicBool) -> Result<Document, &'static str> {
    let mut doc = Document::empty();
    if ext == "xls" {
        check_legacy_dimensions(data, cancel)?;
        let mut book = Xls::new(Cursor::new(data)).map_err(|_| "unreadable")?;
        for name in book.sheet_names() {
            check(cancel)?;
            doc.sheet(&name)?;
            let range = book.worksheet_range(&name).map_err(|_| "unreadable")?;
            let (row, col) = range.start().unwrap_or_default();
            for (r, c, v) in range.used_cells() {
                check(cancel)?;
                doc.cell((row + r as u32, col + c as u32), &v.to_string())?;
            }
        }
    } else {
        // Use sparse worksheet readers. A value in XFD1048576 must not
        // allocate an entire sheet. Never evaluate macros or formulas.
        let mut zip = super::office::archive(data)?;
        let mut remaining = 64 * 1024 * 1024;
        for i in 0..zip.len() {
            check(cancel)?;
            let part = zip.by_index_raw(i).map_err(|_| "unreadable")?;
            let name = part.name().map_err(|_| "unreadable")?;
            if name.ends_with(".xml") || name.ends_with(".rels") {
                if part.size() > remaining {
                    return Err("too large");
                }
                remaining -= part.size();
            }
        }
        drop(zip);
        let mut book = Xlsx::new(Cursor::new(data)).map_err(|_| "unreadable")?;
        for name in book.sheet_names() {
            check(cancel)?;
            doc.sheet(&name)?;
            let mut reader = book
                .worksheet_cells_reader(&name)
                .map_err(|_| "unreadable")?;
            while let Some(cell) = reader.next_cell().map_err(|_| "unreadable")? {
                check(cancel)?;
                let pos = cell.get_position();
                match cell.get_value() {
                    DataRef::Empty => (),
                    DataRef::SharedString(s) => doc.cell(pos, s)?,
                    DataRef::String(s) => doc.cell(pos, s)?,
                    v => doc.cell(pos, &Data::from(v.clone()).to_string())?,
                }
            }
        }
    }
    doc.finish()
}

// The legacy BIFF reader materializes dense ranges, including cached formula
// results. Bound the actual cell extents before letting it allocate them.
fn check_legacy_dimensions(data: &[u8], cancel: &AtomicBool) -> Result<(), &'static str> {
    use std::io::Read;
    let mut cfb = cfb::CompoundFile::open(Cursor::new(data)).map_err(|_| "unreadable")?;
    let path = if cfb.is_stream("Workbook") {
        "Workbook"
    } else {
        "Book"
    };
    let mut stream = cfb.open_stream(path).map_err(|_| "unreadable")?;
    if stream.len() > MAX_TEXT as u64 {
        return Err("too large");
    }
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).map_err(|_| "unreadable")?;
    let word = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]) as usize;
    let (mut rows, mut cols, mut total) = (0, 0, 0);
    let mut b = bytes.as_slice();
    while b.len() >= 4 {
        check(cancel)?;
        let (op, len) = (word(b), word(&b[2..]));
        let record = b.get(4..4 + len).ok_or("unreadable")?;
        b = &b[4 + len..];
        match op {
            0x002f => return Err("encrypted"),
            0x000a => {
                total += rows * cols;
                rows = 0;
                cols = 0;
            }
            0x0203..=0x0205 | 0xd6 | 0x27e | 0xfd | 0xbd | 6 if len >= 4 => {
                rows = rows.max(word(record) + 1);
                cols = cols.max(
                    1 + word(if op == 0xbd {
                        &record[len - 2..]
                    } else {
                        &record[2..]
                    }),
                );
                if cols > 256 || total + rows * cols > 1_000_000 {
                    return Err("too large");
                }
            }
            _ => (),
        }
    }
    Ok(())
}

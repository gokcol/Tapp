//! lopdf materializes every operation and its operands before extracting text.
//! A few MiB of vector paths can become millions of heap allocations. Compact
//! these streams in place, leaving the actual text parsing and fonts to lopdf.
use std::sync::atomic::{AtomicBool, Ordering};

const BLOCK: usize = 64 * 1024;

fn delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"\0()<>[]{}/%".contains(&byte)
}

// Find complete top-level operators only. In particular, a line break or a
// drawing command inside a string, property dictionary or array is just data.
// If a boundary is uncertain, pass the remaining bytes through unchanged.
pub(super) fn trim(data: &mut Vec<u8>, cancel: &AtomicBool) -> Result<(), &'static str> {
    if data.len() < BLOCK {
        return Ok(());
    }

    let (mut pos, mut start, mut written, mut depth) = (0, 0, 0, 0usize);
    let mut next_check = 0;
    while pos < data.len() {
        if pos >= next_check {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled");
            }
            next_check = pos + BLOCK;
        }
        let first = data[pos];
        pos += 1;
        match first {
            b'%' => {
                while pos < data.len() && !matches!(data[pos], b'\r' | b'\n') {
                    pos += 1;
                }
            }
            b'(' => {
                let mut level = 1;
                while pos < data.len() && level > 0 {
                    match data[pos] {
                        b'\\' => pos += 1,
                        b'(' => level += 1,
                        b')' => level -= 1,
                        _ => {}
                    }
                    pos += 1;
                }
            }
            b'<' if data.get(pos) == Some(&b'<') => {
                pos += 1;
                depth += 1;
            }
            b'<' => {
                while pos < data.len() && data[pos] != b'>' {
                    pos += 1;
                }
                pos += 1;
            }
            b'>' if depth > 0 && data.get(pos) == Some(&b'>') => {
                pos += 1;
                depth -= 1;
            }
            b'[' => depth += 1,
            b']' if depth > 0 => depth -= 1,
            b'/' => {
                while pos < data.len() && !delimiter(data[pos]) {
                    pos += 1;
                }
            }
            b')' | b'>' | b']' | b'{' | b'}' => break,
            c if c.is_ascii_alphabetic() || b"*'\"".contains(&c) => {
                let token = pos - 1;
                while pos < data.len()
                    && (data[pos].is_ascii_alphabetic() || b"*'\"".contains(&data[pos]))
                {
                    pos += 1;
                }
                if depth != 0 {
                    continue;
                }
                match &data[token..pos] {
                    // Inline images contain arbitrary binary data. Never scan
                    // them for operator names or guess where the image ends.
                    b"BI" | b"ID" => break,
                    b"true" | b"false" | b"null" => continue,
                    b"m" | b"l" | b"c" | b"v" | b"y" | b"h" | b"re" | b"S" | b"s" | b"f" | b"F"
                    | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" | b"W" | b"W*" | b"q" | b"Q"
                    | b"cm" | b"w" | b"J" | b"j" | b"M" | b"d" | b"ri" | b"i" | b"gs" | b"CS"
                    | b"cs" | b"SC" | b"SCN" | b"sc" | b"scn" | b"G" | b"g" | b"RG" | b"rg"
                    | b"K" | b"k" | b"sh" | b"Do" => {}
                    _ => {
                        data.copy_within(start..pos, written);
                        written += pos - start;
                    }
                }
                start = pos;
            }
            _ => {}
        }
    }
    data.copy_within(start.., written);
    data.truncate(written + data.len() - start);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_paths_shrink_without_touching_strings_arrays_or_inline_images() {
        let mut page = b"q 1 2 m 3 4 l 5 6 7 8 9 0 c S Q\n".repeat(50_000);
        let prefix = br#"% strange ( BI /foo
/Span << /ActualText (q) /Other [ 1 2 ] >> BDC
BT /q 12 Tf (hello \(m\) (W*) q) Tj [(c) -150 <6162>] TJ
(quote) ' 1 2 (word) " T* ET EMC"#;
        page.extend_from_slice(prefix);
        page.extend_from_slice(b" 10 10 m 20 20 l S");
        let tail = b" BI /W 1 /H 1 ID \x00\xff q Q EI BT (after) Tj ET";
        page.extend_from_slice(tail);
        assert_eq!(trim(&mut page, &AtomicBool::new(true)), Err("cancelled"));
        trim(&mut page, &AtomicBool::new(false)).unwrap();
        assert_eq!(page, [b"\n".as_slice(), prefix, tail].concat());
    }

    #[test]
    fn truncated_strings_and_comments_do_not_turn_into_operators() {
        for tail in [
            b" (abc q Q m \\".as_slice(),
            b" % l S",
            b" [ (q) m",
            b" <aaaa",
        ] {
            let mut page = b"1 2 l ".repeat(12_000);
            page.extend_from_slice(tail);
            trim(&mut page, &AtomicBool::new(false)).unwrap();
            assert_eq!(page, [b" ".as_slice(), tail].concat());
        }
    }
}

use super::{
    append, append_encoded, check, unhex, AtomicBool, Document, Encoding, Extract, MAX_TEXT,
};
use encoding_rs::{MACINTOSH, UTF_8, WINDOWS_1252};

#[derive(Clone, Copy)]
struct Style {
    encoding: &'static Encoding,
    ignored: bool,
    hidden: bool,
    fallback: u8,
}

fn codepage(number: i32) -> Extract<&'static Encoding> {
    match number {
        65001 => Ok(UTF_8),
        10000 => Ok(MACINTOSH),
        932 => Ok(encoding_rs::SHIFT_JIS),
        936 => Ok(encoding_rs::GBK),
        949 => Ok(encoding_rs::EUC_KR),
        950 => Ok(encoding_rs::BIG5),
        n => Encoding::for_label(format!("windows-{n}").as_bytes()).ok_or("unreadable"),
    }
}

// Control words have an optional signed argument and consume at most one space.
fn control<'a>(bytes: &'a [u8], pos: &mut usize) -> Extract<(&'a str, Option<i32>)> {
    let start = *pos;
    while bytes.get(*pos).is_some_and(u8::is_ascii_alphabetic) {
        *pos += 1;
        if *pos - start > 32 {
            return Err("unreadable");
        }
    }
    let word = std::str::from_utf8(&bytes[start..*pos]).map_err(|_| "unreadable")?;
    let start = *pos;
    if bytes.get(*pos) == Some(&b'-') && bytes.get(*pos + 1).is_some_and(u8::is_ascii_digit) {
        *pos += 1;
    }
    while bytes.get(*pos).is_some_and(u8::is_ascii_digit) {
        *pos += 1;
        if *pos - start > 11 {
            return Err("unreadable");
        }
    }
    let arg = if start != *pos {
        Some(
            std::str::from_utf8(&bytes[start..*pos])
                .ok()
                .and_then(|n| n.parse().ok())
                .ok_or("unreadable")?,
        )
    } else {
        None
    };
    if bytes.get(*pos) == Some(&b' ') {
        *pos += 1;
    }
    Ok((word, arg))
}

fn unicode(text: &mut String, high: &mut Option<u16>, arg: i32) -> Extract<()> {
    if !(-32768..=65535).contains(&arg) {
        return Err("unreadable");
    }
    let unit = arg as u16;
    let c = if let Some(first) = high.take() {
        if !(0xdc00..=0xdfff).contains(&unit) {
            return Err("unreadable");
        }
        char::decode_utf16([first, unit])
            .next()
            .unwrap()
            .map_err(|_| "unreadable")?
    } else if (0xd800..=0xdbff).contains(&unit) {
        *high = Some(unit);
        return Ok(());
    } else {
        char::from_u32(u32::from(unit)).ok_or("unreadable")?
    };
    append(text, c.encode_utf8(&mut [0; 4]))
}

pub(super) fn read(data: &[u8], cancel: &AtomicBool) -> Extract<Document> {
    if !data.starts_with(br"{\rtf") || !data.get(5).is_some_and(u8::is_ascii_digit) {
        return Err("unreadable");
    }
    let mut doc = Document::empty();
    let mut style = Style {
        encoding: WINDOWS_1252,
        ignored: false,
        hidden: false,
        fallback: 1,
    };
    let mut groups = Vec::new();
    let mut pending = Vec::new();
    let mut high = None;
    let mut skip = 0;
    let mut pos = 0;
    let mut next_check = 0;
    while pos < data.len() {
        if pos >= next_check {
            check(cancel)?;
            next_check = pos + 16384;
        }
        let b = data[pos];
        pos += 1;
        let flush = |doc: &mut Document, pending: &mut Vec<u8>| -> Extract<()> {
            if high.is_some() && !pending.is_empty() {
                return Err("unreadable");
            }
            append_encoded(&mut doc.text, pending, style.encoding, cancel)?;
            pending.clear();
            Ok(())
        };
        // Long unformatted runs need no second document-sized allocation.
        // Multibyte encodings must preserve characters split across escapes.
        if pending.len() >= 16384 && style.encoding.is_single_byte() {
            flush(&mut doc, &mut pending)?;
        }
        match b {
            b'{' | b'}' => {
                flush(&mut doc, &mut pending)?;
                skip = 0;
                if b == b'{' {
                    if groups.len() >= 256 {
                        return Err("too large");
                    }
                    groups.push(style);
                } else {
                    style = groups.pop().ok_or("unreadable")?;
                    if groups.is_empty() {
                        if high.is_some()
                            || !data[pos..]
                                .iter()
                                .all(|b| b.is_ascii_whitespace() || *b == 0)
                        {
                            return Err("unreadable");
                        }
                        return Ok(doc);
                    }
                }
            }
            b'\r' | b'\n' => (),
            b'\\' => {
                let symbol = *data.get(pos).ok_or("unreadable")?;
                let (word, arg) = if symbol.is_ascii_alphabetic() {
                    control(data, &mut pos)?
                } else {
                    pos += 1;
                    if symbol == b'\'' {
                        let byte = unhex(&data[pos..])?;
                        pos += 2;
                        if skip > 0 {
                            skip -= 1;
                        } else if !style.ignored && !style.hidden {
                            pending.push(byte);
                        }
                        continue;
                    }
                    (
                        std::str::from_utf8(&data[pos - 1..pos]).map_err(|_| "unreadable")?,
                        None,
                    )
                };
                // Binary payloads can contain braces and control bytes.
                if word == "bin" {
                    let n = usize::try_from(arg.ok_or("unreadable")?).map_err(|_| "unreadable")?;
                    if n > data.len() - pos {
                        return Err("unreadable");
                    }
                    pos += n;
                }
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                if style.ignored {
                    continue;
                }
                flush(&mut doc, &mut pending)?;
                match word {
                    "*" | "fonttbl" | "colortbl" | "stylesheet" | "filetbl" | "listtable"
                    | "listoverridetable" | "info" | "pict" | "shppict" | "nonshppict"
                    | "object" | "objdata" | "fldinst" | "datafield" | "xmlnstbl" | "generator"
                    | "themedata" | "datastore" | "revtbl" | "annotation" | "rsidtbl"
                    | "fontemb" | "private" => style.ignored = true,
                    "v" => style.hidden = arg != Some(0),
                    "plain" => style.hidden = false,
                    "ansicpg" => style.encoding = codepage(arg.ok_or("unreadable")?)?,
                    "mac" => style.encoding = MACINTOSH,
                    "uc" => {
                        style.fallback =
                            u8::try_from(arg.ok_or("unreadable")?).map_err(|_| "unreadable")?
                    }
                    _ if style.hidden => (),
                    "u" => {
                        unicode(&mut doc.text, &mut high, arg.ok_or("unreadable")?)?;
                        skip = style.fallback;
                    }
                    _ => {
                        let output = match word {
                            "\\" | "{" | "}" => word,
                            "par" | "line" | "row" | "page" | "sect" | "\r" | "\n" => "\n",
                            "tab" | "cell" => "\t",
                            "~" => " ",
                            "_" => "\u{2011}",
                            "endash" => "–",
                            "emdash" => "—",
                            "lquote" => "‘",
                            "rquote" => "’",
                            "ldblquote" => "“",
                            "rdblquote" => "”",
                            "bullet" => "•",
                            _ => continue,
                        };
                        append(&mut doc.text, output)?;
                    }
                }
            }
            _ if skip > 0 => skip -= 1,
            _ if style.ignored || style.hidden => (),
            0 => return Err("unreadable"),
            _ => {
                if pending.len() >= MAX_TEXT {
                    return Err("too large");
                }
                pending.push(b);
            }
        }
    }
    Err("unreadable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_destinations_and_combines_unicode_fallbacks() {
        let data =
            br"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Typeface;}}{\*\unknown internal}{\info Hidden}
           "
            .as_slice();
        let end = br"{\pict\bin3 }{}}
{\field{\*\fldinst HYPERLINK bogus}{\fldrslt Caf\'e9}}\par \u304?stanbul {\uc2\u287\'67?}\u-10179?\u-8638?{\v invisible}\tab \{x\}}";
        let mut input = data.to_vec();
        input.extend_from_slice(end);
        let doc = read(&input, &AtomicBool::new(false)).unwrap();
        assert_eq!(doc.text.trim(), "Café\nİstanbul ğ🙂\t{x}");
    }

    #[test]
    fn mixed_codepages_and_group_limits() {
        let data = br"{\rtf1\ansi{\ansicpg1254\'ddstanbul} {\ansicpg65001\'c3\'a9} \'e9}";
        let doc = read(data, &AtomicBool::new(false)).unwrap();
        assert_eq!(doc.text, "İstanbul é é");
        let deep = format!(r"{{\rtf1 {}X{}", "{".repeat(256), "}".repeat(257));
        assert!(matches!(
            read(deep.as_bytes(), &AtomicBool::new(false)),
            Err("too large")
        ));
    }

    #[test]
    fn malformed_groups_and_binary_lengths_are_rejected() {
        for input in [
            r"{\rtf1 unfinished",
            r"{\rtf1 \bin99 xx}",
            r"{\rtf1 \'xx}",
            r"{\rtf1 \u-10179?}",
            r"{\rtf1 \uc-1 x}",
            r"{\rtf1 x}garbage",
        ] {
            assert!(
                read(input.as_bytes(), &AtomicBool::new(false)).is_err(),
                "{input}"
            );
        }
    }
}

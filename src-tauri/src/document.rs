//! Local text extraction. No filesystem access or external document relationships.
use encoding_rs::{DecoderResult, Encoding, UTF_8};
use quick_xml::{
    escape::resolve_xml_entity,
    events::Event,
    name::{Namespace, ResolveResult},
    reader::NsReader,
};
use std::{
    borrow::Cow,
    io::{Cursor, Read},
    sync::atomic::{AtomicBool, Ordering},
};
use zip::{result::ZipError, ZipArchive};

const LIMIT: usize = 16 * 1024 * 1024;
const CHUNK: usize = 32 * 1024;
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT_WORD: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

pub(crate) fn check(cancel: &AtomicBool) -> Result<(), &'static str> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled");
    }
    Ok(())
}

pub(crate) fn plain_text(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "rst" | "json"
    )
}

// Files read directly from disk already own the bytes. Keep that allocation
// for UTF-8, including when a complex query needs the complete document.
pub(crate) fn into_text(mut data: Vec<u8>, cancel: &AtomicBool) -> Result<String, &'static str> {
    check(cancel)?;
    let (encoding, skip) = Encoding::for_bom(&data).unwrap_or((UTF_8, 0));
    if encoding != UTF_8 {
        return Ok(decode(&data, cancel)?.into_owned());
    }
    if data.len() - skip > LIMIT {
        return Err("too large");
    }
    if skip > 0 {
        data.drain(..skip);
    }
    let text = String::from_utf8(data).map_err(|_| "unreadable")?;
    validate_text(&text, cancel)?;
    Ok(text)
}

pub fn extract(data: &[u8], ext: &str, cancel: &AtomicBool) -> Result<String, &'static str> {
    check(cancel)?;
    let text = match ext {
        _ if plain_text(ext) => decode(data, cancel)?.into_owned(),
        "docx" => docx(data, cancel)?,
        _ => return Err("unreadable"),
    };
    check(cancel)?;
    if text.trim().is_empty() {
        return Err("no text");
    }
    Ok(text)
}

// Accept UTF-8 and explicitly marked UTF-16. Never turn bad bytes into
// replacement characters: that could make a negative search appear to match.
pub(crate) fn decode<'a>(
    data: &'a [u8],
    cancel: &AtomicBool,
) -> Result<Cow<'a, str>, &'static str> {
    let (encoding, skip) = Encoding::for_bom(data).unwrap_or((UTF_8, 0));
    let mut bytes = &data[skip..];
    let text = if encoding == UTF_8 {
        if bytes.len() > LIMIT {
            return Err("too large");
        }
        Cow::Borrowed(std::str::from_utf8(bytes).map_err(|_| "unreadable")?)
    } else {
        let mut decoder = encoding.new_decoder_without_bom_handling();
        let mut output = String::new();
        let mut buf = [0; CHUNK];
        loop {
            check(cancel)?;
            let (status, read, written) =
                decoder.decode_to_utf8_without_replacement(bytes, &mut buf, true);
            if output.len() + written > LIMIT {
                return Err("too large");
            }
            output.push_str(std::str::from_utf8(&buf[..written]).map_err(|_| "unreadable")?);
            bytes = &bytes[read..];
            match status {
                DecoderResult::InputEmpty => break,
                DecoderResult::Malformed(..) => return Err("unreadable"),
                DecoderResult::OutputFull => (),
            }
        }
        Cow::Owned(output)
    };
    validate_text(&text, cancel)?;
    Ok(text)
}

pub(crate) fn validate_text(text: &str, cancel: &AtomicBool) -> Result<(), &'static str> {
    for block in text.as_bytes().chunks(CHUNK) {
        check(cancel)?;
        if block
            .iter()
            .any(|b| matches!(b, 0..=8 | 11 | 14..=31 | 127))
        {
            return Err("unreadable");
        }
    }
    Ok(())
}

fn docx(data: &[u8], cancel: &AtomicBool) -> Result<String, &'static str> {
    // Password-protected Office files normally wrap the ZIP in a compound
    // document. Its directory entries start with a UTF-16LE stream name.
    if data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
        let name: Vec<_> = "EncryptedPackage\0"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let (entries, _) = data.as_chunks::<128>();
        if entries.iter().any(|entry| entry.starts_with(&name)) {
            return Err("encrypted");
        }
        return Err("unreadable");
    }
    let mut archive = ZipArchive::new(Cursor::new(data)).map_err(|_| "unreadable")?;
    let mut part = archive.by_name("word/document.xml").map_err(|e| match e {
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => "encrypted",
        _ => "unreadable",
    })?;
    if !part.is_file() {
        return Err("unreadable");
    }
    if part.size() > LIMIT as u64 {
        return Err("too large");
    }
    // Enforce the cap on actual decompressed bytes as well as the ZIP header.
    let mut xml = Vec::new();
    let mut buf = [0; CHUNK];
    loop {
        check(cancel)?;
        let n = part.read(&mut buf).map_err(|_| "unreadable")?;
        if n == 0 {
            break;
        }
        if xml.len() + n > LIMIT {
            return Err("too large");
        }
        xml.extend_from_slice(&buf[..n]);
    }
    if xml.len() as u64 != part.size() {
        return Err("unreadable");
    }
    body_text(&decode(&xml, cancel)?, cancel)
}

// Keep runs together and start a new line for every paragraph (including
// empty paragraphs and paragraphs in table cells), so locators stay stable.
fn body_text(xml: &str, cancel: &AtomicBool) -> Result<String, &'static str> {
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut output = String::new();
    let (mut depth, mut paragraphs, mut run) = (0usize, 0usize, 0usize);
    let (mut root, mut seen_body, mut body, mut in_text) = (false, false, false, false);

    loop {
        check(cancel)?;
        let (ns, event) = reader.read_resolved_event().map_err(|_| "unreadable")?;
        let word = matches!(ns, ResolveResult::Bound(Namespace(WORD | STRICT_WORD)));
        match event {
            Event::Start(tag) => {
                depth += 1;
                if depth > 256 || in_text {
                    return Err("unreadable");
                }
                let name = tag.local_name();
                let name = name.as_ref();
                if depth == 1 {
                    if root || !word || name != "document" {
                        return Err("unreadable");
                    }
                    root = true;
                } else if word && depth == 2 && name == "body" {
                    if seen_body {
                        return Err("unreadable");
                    }
                    seen_body = true;
                    body = true;
                } else if word && body {
                    match name {
                        "p" => paragraphs += 1,
                        "r" if paragraphs > 0 => run = depth,
                        "t" if paragraphs > 0 => in_text = true,
                        "tab" if depth == run + 1 => output.push('\t'),
                        "br" | "cr" if depth == run + 1 => output.push(' '),
                        "noBreakHyphen" if depth == run + 1 => output.push('‑'),
                        _ => (),
                    }
                }
            }
            Event::End(tag) => {
                if word && body {
                    match tag.local_name().as_ref() {
                        "t" => in_text = false,
                        "r" => run = 0,
                        "p" => {
                            output.push('\n');
                            paragraphs -= 1;
                        }
                        "body" if depth == 2 => body = false,
                        _ => (),
                    }
                }
                depth -= 1;
            }
            Event::Text(s) if in_text => append_run(&mut output, &s.xml10_content()),
            Event::CData(s) if in_text => append_run(&mut output, &s.xml10_content()),
            Event::GeneralRef(r) if in_text => {
                match r.resolve_char_ref().map_err(|_| "unreadable")? {
                    Some('\r' | '\n') => output.push(' '),
                    Some(c) if c < ' ' && c != '\t' => return Err("unreadable"),
                    Some(c) => output.push(c),
                    None => output.push_str(resolve_xml_entity(&r).ok_or("unreadable")?),
                }
            }
            Event::DocType(_) => return Err("unreadable"),
            Event::Text(s) if depth == 0 && !s.trim().is_empty() => return Err("unreadable"),
            Event::Eof if depth != 0 || !seen_body => return Err("unreadable"),
            Event::Eof => break,
            _ => (),
        }
        if output.len() > LIMIT {
            return Err("too large");
        }
    }
    output.pop(); // Remove the separator after the final paragraph.
    Ok(output)
}

fn append_run(output: &mut String, text: &str) {
    if text.contains('\n') {
        output.push_str(&text.replace('\n', " "));
    } else {
        output.push_str(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    static ACTIVE: AtomicBool = AtomicBool::new(false);

    fn package(xml: &str) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("word/header1.xml", options).unwrap();
        zip.write_all(b"Header should not match").unwrap();
        zip.start_file("word/document.xml", options).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn document(body: &str) -> Vec<u8> {
        package(&format!(
            r#"<w:document xmlns:w="{WORD}"><w:body>{body}</w:body></w:document>"#
        ))
    }

    #[test]
    fn decodes_plain_text_with_unicode_and_boms() {
        let text = "İstanbul,ŋ\nfrançais,🙂";
        for ext in ["txt", "md", "markdown", "csv", "tsv"] {
            assert_eq!(extract(text.as_bytes(), ext, &ACTIVE).unwrap(), text);
        }
        let with_bom = format!("\u{feff}{text}");
        assert_eq!(extract(with_bom.as_bytes(), "txt", &ACTIVE).unwrap(), text);
        let le: Vec<_> = with_bom.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<_> = with_bom.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(extract(&le, "txt", &ACTIVE).unwrap(), text);
        assert_eq!(extract(&be, "txt", &ACTIVE).unwrap(), text);
        let large = "🙂文".repeat(CHUNK);
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(large.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(extract(&bytes, "txt", &ACTIVE).unwrap(), large);
    }

    #[test]
    fn owned_text_reuses_utf8_bytes_and_rejects_control_characters() {
        for bytes in ["ordinary text", "\u{feff}Straße", "İstanbul,ŋ\nfrançais,🙂"] {
            let data = bytes.as_bytes().to_vec();
            let ptr = data.as_ptr();
            let text = into_text(data, &ACTIVE).unwrap();
            assert_eq!(text.as_ptr(), ptr);
            assert_eq!(text, decode(bytes.as_bytes(), &ACTIVE).unwrap());
        }
        assert_eq!(into_text(b"bad\0text".to_vec(), &ACTIVE), Err("unreadable"));
    }

    #[test]
    fn skips_binary_invalid_or_blank_text() {
        for data in [
            &b"x\0abc"[..],
            b"\x7fELF",
            b"x\xff",
            b"\xff\xfeA",
            b"\xfe\xff\xd8\x00",
        ] {
            assert_eq!(extract(data, "txt", &ACTIVE), Err("unreadable"));
        }
        assert_eq!(extract(b" \n\t", "txt", &ACTIVE), Err("no text"));
        assert_eq!(
            extract(b"x", "txt", &AtomicBool::new(true)),
            Err("cancelled")
        );
        assert_eq!(
            extract(&vec![b'a'; LIMIT + 1], "md", &ACTIVE),
            Err("too large")
        );
    }

    #[test]
    fn docx_preserves_runs_spaces_table_paragraphs_and_references() {
        let data = document(
            r#"
          <w:p><w:r><w:t>İstan</w:t></w:r><w:r><w:t xml:space="preserve">bul &amp; </w:t>
            <w:t>&#x130;&#122;mir</w:t><w:tab/><w:t>2026</w:t></w:r></w:p>
          <w:p/>
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t><![CDATA[A < B]]></w:t><w:br/>
            <w:t>ok</w:t><w:delText>old</w:delText></w:r></w:p></w:tc></w:tr></w:tbl>
        "#,
        );
        assert_eq!(
            extract(&data, "docx", &ACTIVE).unwrap(),
            "İstanbul & İzmir\t2026\n\nA < B ok"
        );
        let strict = package(&format!(
            r#"<document xmlns="{STRICT_WORD}"><body><p><r><t>strict</t></r></p></body></document>"#
        ));
        assert_eq!(extract(&strict, "docx", &ACTIVE).unwrap(), "strict");
    }

    #[test]
    fn docx_refuses_incomplete_external_and_empty_content() {
        assert_eq!(extract(b"bad zip", "docx", &ACTIVE), Err("unreadable"));
        for data in [
            document("<w:p><w:r><w:t>broken</w:r></w:p>"),
            package(&format!(r#"<w:document xmlns:w="{WORD}"><w:body><w:p/>"#)),
            package(&format!(
                r#"<!DOCTYPE document SYSTEM "file:///unused"><document xmlns="{WORD}"><body/></document>"#
            )),
            document("<w:p><w:r><w:t>&unknown;</w:t></w:r></w:p>"),
        ] {
            assert_eq!(extract(&data, "docx", &ACTIVE), Err("unreadable"));
        }
        assert_eq!(
            extract(&document("<w:p/>"), "docx", &ACTIVE),
            Err("no text")
        );
        assert_eq!(
            extract(&document(""), "docx", &AtomicBool::new(true)),
            Err("cancelled")
        );
    }

    #[test]
    fn encrypted_office_wrappers_are_reported_separately() {
        let mut wrapper = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
        wrapper.resize(512, 0);
        assert_eq!(extract(&wrapper, "docx", &ACTIVE), Err("unreadable"));
        wrapper.extend(
            "EncryptedPackage\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        wrapper.resize(1024, 0);
        assert_eq!(extract(&wrapper, "docx", &ACTIVE), Err("encrypted"));
    }

    #[test]
    fn docx_checks_inflated_member_size() {
        let compressed = package(&"X".repeat(LIMIT + 1));
        assert!(compressed.len() < LIMIT);
        assert_eq!(extract(&compressed, "docx", &ACTIVE), Err("too large"));
    }
}

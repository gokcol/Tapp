//! Local readers for books, email messages and rich text. All limits apply
//! before text is handed to the matcher or persisted in the shared index.
mod eml;
mod epub;
mod rtf;

use super::{markup, office, Document, MAX_FILE, MAX_TEXT};
use crate::document::{check, decode};
use encoding_rs::{DecoderResult, Encoding};
use std::sync::atomic::AtomicBool;

type Extract<T> = Result<T, &'static str>;

pub(super) fn extract(data: &[u8], ext: &str, cancel: &AtomicBool) -> Extract<Document> {
    check(cancel)?;
    if data.len() > MAX_FILE {
        return Err("too large");
    }
    let document = match ext {
        "epub" => epub::read(data, cancel),
        "rtf" => rtf::read(data, cancel),
        "eml" => eml::read(data, cancel),
        _ => Err("unreadable"),
    }?;
    check(cancel)?;
    document.finish()
}

fn append(text: &mut String, value: &str) -> Extract<()> {
    if text.len() + value.len() > MAX_TEXT {
        return Err("too large");
    }
    text.push_str(value);
    Ok(())
}

// Decode in bounded chunks so a legacy charset cannot expand a large
// body into an oversized temporary UTF-8 string.
fn append_encoded(
    text: &mut String,
    mut bytes: &[u8],
    encoding: &'static Encoding,
    cancel: &AtomicBool,
) -> Extract<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    if encoding.is_ascii_compatible() && bytes.is_ascii() {
        return append(text, std::str::from_utf8(bytes).map_err(|_| "unreadable")?);
    }
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut buffer = [0; 4096];
    loop {
        check(cancel)?;
        let (status, read, written) =
            decoder.decode_to_utf8_without_replacement(bytes, &mut buffer, true);
        append(
            text,
            std::str::from_utf8(&buffer[..written]).map_err(|_| "unreadable")?,
        )?;
        bytes = &bytes[read..];
        match status {
            DecoderResult::InputEmpty => return Ok(()),
            DecoderResult::Malformed(..) => return Err("unreadable"),
            DecoderResult::OutputFull => (),
        }
    }
}

fn unhex(bytes: &[u8]) -> Extract<u8> {
    let digit = |byte: &u8| (*byte as char).to_digit(16).ok_or("unreadable");
    match bytes {
        [a, b, ..] => Ok((digit(a)? * 16 + digit(b)?) as u8),
        _ => Err("unreadable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_bad_input() {
        for ext in ["rtf", "eml", "epub"] {
            assert!(matches!(
                extract(b"bad", ext, &AtomicBool::new(true)),
                Err("cancelled")
            ));
            assert!(extract(b"bad", ext, &AtomicBool::new(false)).is_err());
        }
    }
}

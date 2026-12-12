//! Read display headers and inline text only. Multipart boundaries are
//! recognized on whole lines. Attached files and other messages are skipped
//! before transfer decoding.
use super::{
    append, append_encoded, check, markup, unhex, AtomicBool, Document, Encoding, Extract,
    MAX_FILE, MAX_TEXT,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use encoding_rs::UTF_8;
use std::borrow::Cow;

fn transfer<'a>(bytes: &'a [u8], method: &str, cancel: &AtomicBool) -> Extract<Cow<'a, [u8]>> {
    let mut output = Vec::new();
    match method {
        "b" | "base64" => {
            let mut block = Vec::with_capacity(16384);
            for chunk in bytes.chunks(16384) {
                check(cancel)?;
                for &b in chunk {
                    if b.is_ascii_whitespace() {
                        continue;
                    }
                    block.push(b);
                    if block.len() == 16384 {
                        STANDARD
                            .decode_vec(&block, &mut output)
                            .map_err(|_| "unreadable")?;
                        block.clear();
                        if output.len() > MAX_TEXT {
                            return Err("too large");
                        }
                    }
                }
            }
            STANDARD
                .decode_vec(block, &mut output)
                .map_err(|_| "unreadable")?;
        }
        "q" | "quoted-printable" => {
            let mut i = 0;
            let mut next_check = 0;
            while i < bytes.len() {
                if i >= next_check {
                    check(cancel)?;
                    next_check = i + 16384;
                    if output.len() > MAX_TEXT {
                        return Err("too large");
                    }
                }
                match bytes[i] {
                    b'=' if bytes[i..].starts_with(b"=\r\n") => i += 3,
                    b'=' if bytes[i..].starts_with(b"=\n") => i += 2,
                    b'=' => {
                        output.push(unhex(&bytes[i + 1..])?);
                        i += 3;
                    }
                    b'_' if method == "q" => {
                        output.push(b' ');
                        i += 1;
                    }
                    b => {
                        output.push(b);
                        i += 1;
                    }
                }
            }
        }
        "" | "7bit" | "8bit" | "binary" => return Ok(Cow::Borrowed(bytes)),
        _ => return Err("unreadable"),
    }
    if output.len() > MAX_TEXT {
        return Err("too large");
    }
    Ok(Cow::Owned(output))
}

fn charset(label: &str) -> Extract<&'static Encoding> {
    Encoding::for_label(label.split('*').next().unwrap_or("").as_bytes()).ok_or("unreadable")
}

// Adjacent RFC 2047 words are joined without their intervening folded spaces.
fn header_text(mut value: &str, out: &mut String, cancel: &AtomicBool) -> Extract<()> {
    let mut adjacent = false;
    while let Some(start) = value.find("=?") {
        check(cancel)?;
        let tail = &value[start + 2..];
        // Bound the scan even when a broken header repeats the opening
        // marker thousands of times without a terminating marker.
        let prefix = &tail[..tail.floor_char_boundary(1024)];
        let word = prefix.split_once('?').and_then(|(label, rest)| {
            let (method, rest) = rest.split_once('?')?;
            let (payload, rest) = rest.split_once("?=")?;
            Some((label, method, payload, &tail[prefix.len() - rest.len()..]))
        });
        let Some((label, method @ ("b" | "B" | "q" | "Q"), payload, rest)) = word else {
            append(out, &value[..start + 2])?;
            value = tail;
            adjacent = false;
            continue;
        };
        if !adjacent || !value[..start].trim().is_empty() {
            append(out, &value[..start])?;
        }
        let decoded = transfer(payload.as_bytes(), &method.to_ascii_lowercase(), cancel)?;
        append_encoded(out, &decoded, charset(label)?, cancel)?;
        value = rest;
        adjacent = true;
    }
    append(out, value)
}

#[derive(Default)]
struct Headers {
    media: String,
    disposition: String,
    transfer: String,
}

fn headers<'a>(
    data: &'a [u8],
    text: &mut String,
    top: bool,
    cancel: &AtomicBool,
) -> Extract<(Headers, &'a [u8])> {
    let mut lines = data[..data.len().min(128 * 1024)].split_inclusive(|b| *b == b'\n');
    let mut offset = 0;
    let mut fields: Vec<(&str, String)> = Vec::new();
    loop {
        check(cancel)?;
        let line = lines.next().ok_or("unreadable")?;
        offset += line.len();
        if line == b"\n" || line == b"\r\n" {
            break;
        }
        let line = std::str::from_utf8(line)
            .map_err(|_| "unreadable")?
            .trim_end();
        if line.starts_with([' ', '\t']) {
            let (_, value) = fields.last_mut().ok_or("unreadable")?;
            value.push(' ');
            value.push_str(line.trim_start());
        } else {
            if fields.len() >= 512 {
                return Err("too large");
            }
            let (key, value) = line.split_once(':').ok_or("unreadable")?;
            fields.push((key.trim(), value.trim().to_owned()));
        }
    }
    if top && fields.is_empty() {
        return Err("unreadable");
    }
    let mut headers = Headers::default();
    for (name, value) in fields {
        match name.to_ascii_lowercase().as_str() {
            "content-type" => headers.media = value,
            "content-disposition" => headers.disposition = value,
            "content-transfer-encoding" => headers.transfer = value.to_ascii_lowercase(),
            "subject" | "from" | "to" | "cc" | "date" | "reply-to" if top => {
                append(text, name)?;
                append(text, ": ")?;
                header_text(&value, text, cancel)?;
                append(text, "\n")?;
            }
            _ => (),
        }
    }
    Ok((headers, &data[offset..]))
}

fn token(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn parameter<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    let mut parts = value.split_once(';')?.1;
    loop {
        let (key, tail) = parts.split_once('=')?;
        let tail = tail.trim_start();
        let (value, rest) = if let Some(s) = tail.strip_prefix('"') {
            let (value, rest) = s.split_once('"')?;
            (value, rest.split_once(';').map_or("", |(_, s)| s))
        } else {
            tail.split_once(';').unwrap_or((tail, ""))
        };
        if key.trim().split('*').next()?.eq_ignore_ascii_case(name) {
            return Some(value.trim());
        }
        parts = rest;
    }
}

struct Budget<'a> {
    parts: usize,
    bytes: usize,
    cancel: &'a AtomicBool,
}

impl Budget<'_> {
    // Return whether this part supplied plain text. For alternative
    // representations, keep a single body and prefer the plain version.
    fn part(&mut self, data: &[u8], depth: usize, out: &mut String) -> Extract<bool> {
        check(self.cancel)?;
        if depth > 12 || self.parts >= 256 {
            return Err("too large");
        }
        self.parts += 1;
        self.bytes = self.bytes.checked_sub(data.len()).ok_or("too large")?;
        let (headers, body) = headers(data, out, depth == 0, self.cancel)?;
        if token(&headers.disposition) == "attachment"
            || parameter(&headers.disposition, "filename").is_some()
            || parameter(&headers.media, "name").is_some()
        {
            return Ok(false);
        }
        let media = token(&headers.media);
        if media == "multipart/encrypted" {
            return Err("encrypted");
        }
        if media.starts_with("multipart/") {
            let boundary = parameter(&headers.media, "boundary").ok_or("unreadable")?;
            if boundary.is_empty() || boundary.len() > 256 {
                return Err("unreadable");
            }
            let marker = format!("--{boundary}");
            let alternative = media == "multipart/alternative";
            let mut start = None;
            let mut pos = 0;
            let mut plain = false;
            let base = out.len();
            for line in body.split_inclusive(|b| *b == b'\n') {
                check(self.cancel)?;
                let end = pos;
                pos += line.len();
                let Some(rest) = line.strip_prefix(marker.as_bytes()) else {
                    continue;
                };
                let rest = rest.trim_ascii_end();
                if !rest.is_empty() && rest != b"--" {
                    continue;
                }
                if let Some(begin) = start {
                    let prior = out.len();
                    let added_plain = self.part(&body[begin..end], depth + 1, out)?;
                    if alternative {
                        if added_plain {
                            out.replace_range(base..prior, "");
                            return Ok(true);
                        } else if prior > base {
                            out.truncate(prior);
                        }
                    }
                    plain |= added_plain;
                }
                if rest == b"--" {
                    return Ok(plain);
                }
                start = Some(pos);
            }
            return Err("unreadable");
        }
        if !matches!(media.as_str(), "" | "text/plain" | "text/html") {
            return Ok(false);
        }
        let encoding = parameter(&headers.media, "charset")
            .map(charset)
            .transpose()?
            .unwrap_or(UTF_8);
        let bytes = transfer(body, &headers.transfer, self.cancel)?;
        let before = out.len();
        if media == "text/html" {
            let mut converted = String::new();
            let source = if encoding == UTF_8 {
                bytes.as_ref()
            } else {
                append_encoded(&mut converted, &bytes, encoding, self.cancel)?;
                converted.as_bytes()
            };
            match markup::extract(source, "html", self.cancel) {
                Ok(doc) => append(out, &doc.text)?,
                Err("no text") => (),
                Err(reason) => return Err(reason),
            }
        } else {
            append_encoded(out, &bytes, encoding, self.cancel)?;
        }
        if out[before..].trim().is_empty() {
            out.truncate(before);
            return Ok(false);
        }
        if !out.ends_with('\n') {
            append(out, "\n")?;
        }
        Ok(media != "text/html")
    }
}

pub(super) fn read(data: &[u8], cancel: &AtomicBool) -> Extract<Document> {
    let mut doc = Document::empty();
    Budget {
        parts: 0,
        bytes: 3 * MAX_FILE,
        cancel,
    }
    .part(data, 0, &mut doc.text)?;
    if doc.text.contains('\0') {
        return Err("unreadable");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_alternatives_encoded_headers_body_and_attachment_exclusion() {
        let data = concat!(
            "From: =?utf-8?Q?Andr=C3=A9?= <a@example.com>\r\n",
            "Subject: =?utf-8?B?Q2Fmw6k=?=\r\n =?utf-8?Q?_notes?=\r\n",
            "Content-Type: multipart/mixed; boundary=\"outer\"\r\n\r\n",
            "preamble\r\n--outer\r\nContent-Type: multipart/alternative;\r\n boundary=body\r\n\r\n",
            "--body\r\nContent-Type: text/html\r\n\r\n<p>Redundant</p>\r\n",
            "--body\r\nContent-Type: text/plain; charset=windows-1254\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n\r\n=DDstan=\r\nbul\r\n",
            "--body--\r\n--outer\r\nContent-Type: text/plain\r\n",
            "Content-Disposition: attachment; filename=\"note.txt\"\r\n\r\nPrivate\r\n",
            "--outer\r\nContent-Type: text/plain; name=secret.txt\r\n\r\nOther\r\n--outer--\r\n",
        );
        let doc = read(data.as_bytes(), &AtomicBool::new(false)).unwrap();
        assert_eq!(
            doc.text,
            "From: André <a@example.com>\nSubject: Café notes\nİstanbul\r\n"
        );
    }

    #[test]
    fn multipart_limits_are_enforced_before_decoding() {
        let mut nested = String::from("Content-Type: text/plain\n\ninner\n");
        for level in 0..13 {
            nested = format!("Content-Type: multipart/mixed; boundary=m{level}\n\n--m{level}\n{nested}--m{level}--\n");
        }
        let many = format!(
            "Content-Type: multipart/mixed; boundary=x\n\n{}--x--\n",
            "--x\n\nbody\n".repeat(256)
        );
        for message in [nested, many] {
            assert!(matches!(
                read(message.as_bytes(), &AtomicBool::new(false)),
                Err("too large")
            ));
        }
    }

    #[test]
    fn html_only_mail_and_invalid_entities() {
        let data = b"Content-Type: text/html; charset=UTF-8\nContent-Transfer-Encoding: base64\n\nPHA+Q2Fmw6k8L3A+";
        let doc = read(data, &AtomicBool::new(false)).unwrap();
        assert_eq!(doc.text.trim(), "Café");
        for data in [
            "Subject: bad\nContent-Transfer-Encoding: base64\n\n!!!",
            "Subject: bad\nContent-Type: multipart/mixed; boundary=x\n\n--x\n\nOops",
            "Content-Transfer-Encoding: quoted-printable\n\n=x",
        ] {
            assert!(read(data.as_bytes(), &AtomicBool::new(false)).is_err());
        }
    }
}

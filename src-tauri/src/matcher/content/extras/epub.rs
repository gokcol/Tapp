use super::{
    append, check, decode, markup, office, unhex, AtomicBool, Document, Extract, MAX_TEXT,
};
use quick_xml::events::{BytesStart, Event};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
};
use zip::{result::ZipError, ZipArchive};

// Read only the package and its reading order. Don't walk arbitrary HTML
// assets, follow hyperlinks, touch the filesystem or load remote resources.
struct Book<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    remaining: usize,
    cancel: &'a AtomicBool,
}

impl Book<'_> {
    fn part(&mut self, path: &str, limit: usize) -> Extract<Vec<u8>> {
        check(self.cancel)?;
        let mut part = self.archive.by_name(path).map_err(|error| match error {
            ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => "encrypted",
            _ => "unreadable",
        })?;
        if !part.is_file() {
            return Err("unreadable");
        }
        let limit = limit.min(self.remaining);
        if part.size() > limit as u64 {
            return Err("too large");
        }
        let mut content = Vec::new();
        let mut buffer = [0; 32768];
        loop {
            check(self.cancel)?;
            let n = part.read(&mut buffer).map_err(|_| "unreadable")?;
            if n == 0 {
                break;
            }
            if content.len() + n > limit {
                return Err("too large");
            }
            content.extend_from_slice(&buffer[..n]);
        }
        if content.len() as u64 != part.size() {
            return Err("unreadable");
        }
        self.remaining -= content.len();
        Ok(content)
    }
}

fn attr(tag: &BytesStart<'_>, name: &str) -> Extract<String> {
    for a in tag.attributes() {
        let a = a.map_err(|_| "unreadable")?;
        if a.key.as_ref() == name {
            if a.value.len() > 4096 {
                return Err("too large");
            }
            return quick_xml::escape::unescape(&a.value)
                .map(|value| value.into_owned())
                .map_err(|_| "unreadable");
        }
    }
    Err("unreadable")
}

fn resolve(base: &str, href: &str) -> Extract<String> {
    let raw = href.split(['?', '#']).next().unwrap_or("").as_bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            decoded.push(unhex(&raw[i + 1..])?);
            i += 3;
        } else {
            decoded.push(raw[i]);
            i += 1;
        }
    }
    let path = std::str::from_utf8(&decoded).map_err(|_| "unreadable")?;
    if path.is_empty() || path.starts_with('/') || path.contains([':', '\\', '\0']) {
        return Err("unreadable");
    }
    let mut components = Vec::new();
    for component in base.split('/').chain(path.split('/')) {
        match component {
            "" | "." => (),
            ".." => {
                components.pop().ok_or("unreadable")?;
            }
            s => components.push(s),
        }
    }
    Ok(components.join("/"))
}

pub(super) fn read(data: &[u8], cancel: &AtomicBool) -> Extract<Document> {
    let mut book = Book {
        archive: office::archive(data)?,
        remaining: 32 * 1024 * 1024,
        cancel,
    };
    let mut package = None;
    let container = book.part("META-INF/container.xml", 128 * 1024)?;
    markup::xml(&decode(&container, cancel)?, cancel, |event| {
        if let Event::Start(tag) = event {
            if tag.local_name().as_ref() == "rootfile" && package.is_none() {
                package = Some(resolve("", &attr(&tag, "full-path")?)?);
            }
        }
        Ok(())
    })?;
    let package = package.ok_or("unreadable")?;
    let base = package.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut items = HashMap::new();
    let mut spine = Vec::new();
    let (mut in_manifest, mut in_spine) = (false, false);
    let opf = book.part(&package, 2 * 1024 * 1024)?;
    markup::xml(&decode(&opf, cancel)?, cancel, |event| {
        match event {
            Event::Start(tag) => match tag.local_name().as_ref() {
                "manifest" => in_manifest = true,
                "spine" => in_spine = true,
                "item" if in_manifest => {
                    if items.len() >= 8192 {
                        return Err("too large");
                    }
                    let id = attr(&tag, "id")?;
                    let media = attr(&tag, "media-type")?;
                    let target = match media.as_str() {
                        "application/xhtml+xml" | "text/html" => Some(attr(&tag, "href")?),
                        _ => None,
                    };
                    if items.insert(id, target).is_some() {
                        return Err("unreadable");
                    }
                }
                "itemref" if in_spine => {
                    if spine.len() >= 2000 {
                        return Err("too large");
                    }
                    spine.push(attr(&tag, "idref")?);
                }
                _ => (),
            },
            Event::End(tag) => match tag.local_name().as_ref() {
                "manifest" => in_manifest = false,
                "spine" => in_spine = false,
                _ => (),
            },
            _ => (),
        }
        Ok(())
    })?;
    let mut doc = Document::empty();
    for (i, id) in spine.iter().enumerate() {
        let Some(href) = items.get(id).ok_or("unreadable")? else {
            continue;
        };
        let bytes = book.part(&resolve(base, href)?, MAX_TEXT)?;
        let chapter = match markup::extract(&bytes, "html", cancel) {
            Ok(chapter) => chapter,
            Err("no text") => continue,
            Err(reason) => return Err(reason),
        };
        doc.locations.page_starts.push(doc.text.len());
        doc.locations.labels.push(format!("Chapter {}", i + 1));
        append(&mut doc.text, chapter.text.trim())?;
        append(&mut doc.text, "\n")?;
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    #[test]
    fn spine_order_percent_encoding_subdirectories_and_unlinked_assets() {
        let mut book = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in [
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OPS/Book/content.opf"/></rootfiles></container>"#,
            ),
            (
                "OPS/Book/content.opf",
                r##"<package><manifest>
                <item media-type="application/xhtml+xml" id="A" href="One%20Two.xhtml#chapter"/>
                <item media-type="text/html" id="B" href="../b.html"/>
                <item media-type="text/html" id="orphan" href="http://unused.example"/>
                </manifest><spine><itemref idref="B"/><itemref idref="A"/></spine></package>"##,
            ),
            (
                "OPS/Book/One Two.xhtml",
                "<body><p>Çay &amp; café</p></body>",
            ),
            (
                "OPS/b.html",
                "<html><body><script>NO</script>Hello</body></html>",
            ),
            ("elsewhere.html", "not in spine"),
        ] {
            book.start_file(name, SimpleFileOptions::default()).unwrap();
            book.write_all(text.as_bytes()).unwrap();
        }
        let bytes = book.finish().unwrap().into_inner();
        let doc = read(&bytes, &AtomicBool::new(false)).unwrap();
        assert_eq!(doc.text, "Hello\nÇay & café\n");
        assert_eq!(doc.locations.labels, ["Chapter 1", "Chapter 2"]);
        assert_eq!(doc.locations.page_starts, [0, 6]);
    }

    #[test]
    fn compressed_container_has_a_separate_inflation_budget() {
        let mut book = ZipWriter::new(Cursor::new(Vec::new()));
        book.start_file(
            "META-INF/container.xml",
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        book.write_all(&vec![b' '; 128 * 1024 + 1]).unwrap();
        let bytes = book.finish().unwrap().into_inner();
        assert!(bytes.len() < 128 * 1024);
        assert!(matches!(
            read(&bytes, &AtomicBool::new(false)),
            Err("too large")
        ));
    }

    #[test]
    fn never_resolve_external_or_escaping_links() {
        for path in [
            "https://example.org",
            "..%2f..%2fdata",
            "/tmp/a",
            "x%2",
            "C:\\file",
        ] {
            assert!(resolve("OPS", path).is_err());
        }
    }
}

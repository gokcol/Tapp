mod graphics;

use super::{Document, MAX_TEXT};
use lopdf::{dictionary, LoadOptions, Object};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_PAGES: usize = 2_000;

pub(super) fn extract(
    data: &[u8],
    language: &str,
    cancel: &AtomicBool,
) -> Result<Document, &'static str> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled");
    }
    let options = LoadOptions::with_max_decompressed_size(MAX_TEXT);
    let mut pdf =
        lopdf::Document::load_mem_with_options(data, options).map_err(|_| "unreadable")?;
    if pdf.is_encrypted() {
        return Err("encrypted");
    }
    let pages: Vec<_> = pdf.page_iter().take(MAX_PAGES + 1).collect();
    if pages.len() > MAX_PAGES {
        return Err("too large");
    }

    // lopdf 0.45 enumerates the whole page tree for each extraction call.
    // Point the in-memory catalog at one page at a time. Leave the original
    // Parent links intact so fonts and other inherited resources still work.
    let single_page = if pages.len() > 1 {
        if pdf.max_id == u32::MAX {
            return Err("unreadable");
        }
        let id = pdf.add_object(dictionary! { "Type" => "Pages", "Count" => 1 });
        pdf.catalog_mut()
            .map_err(|_| "unreadable")?
            .set("Pages", id);
        Some(id)
    } else {
        None
    };

    // Reuse a temporary stream ID. Pages can share original streams, so
    // only redirect the page being read and restore its reference afterwards.
    let scratch = (pdf.max_id.checked_add(1).ok_or("unreadable")?, 0);
    let mut text = String::new();
    let mut page_starts = Vec::with_capacity(pages.len());
    let mut ocr_pages = Vec::new();
    let mut incomplete = false;
    for page in pages {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled");
        }
        if let Some(id) = single_page {
            pdf.get_dictionary_mut(id)
                .map_err(|_| "unreadable")?
                .set("Kids", vec![Object::Reference(page)]);
        }
        let mut content = pdf
            .get_page_content_with_limit(page, MAX_TEXT)
            .map_err(|_| "unreadable")?;
        graphics::trim(&mut content, cancel)?;
        // lopdf appends a newline after each stream, including the temporary
        // one. Avoid counting that final separator against the byte limit.
        if content.last() == Some(&b'\n') {
            content.pop();
        }
        pdf.set_object(scratch, lopdf::Stream::new(dictionary! {}, content));
        let dict = pdf.get_dictionary_mut(page).map_err(|_| "unreadable")?;
        let original = dict.remove(b"Contents");
        dict.set("Contents", scratch);
        let mut body = pdf
            .extract_text_with_limit(&[1], MAX_TEXT)
            .map_err(|_| "unreadable")?;
        pdf.objects.remove(&scratch);
        let dict = pdf.get_dictionary_mut(page).map_err(|_| "unreadable")?;
        dict.remove(b"Contents");
        if let Some(original) = original {
            dict.set("Contents", original);
        }
        if !language.is_empty() && !incomplete && body.trim().is_empty() {
            let number = page_starts.len() + 1;
            // Keep native text available even if Poppler is missing or an
            // OCR page times out. Never save a partial read in the index.
            if ocr_pages.len() >= 50 {
                incomplete = true;
            } else {
                match super::ocr::page(data, number, language, cancel) {
                    Ok(text) => {
                        body = text;
                        ocr_pages.push(number);
                    }
                    Err("cancelled") => return Err("cancelled"),
                    Err(_) => incomplete = true,
                }
            }
        }
        if text.len() + body.len() + 1 > MAX_TEXT {
            return Err("too large");
        }
        page_starts.push(text.len());
        text.push_str(&body);
        text.push('\n');
    }
    if text.trim().is_empty() {
        return Err(if incomplete { "OCR failed" } else { "no text" });
    }
    Ok(Document {
        text,
        locations: super::Locations {
            page_starts,
            ocr_pages,
            incomplete,
            ..Default::default()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Stream;

    #[test]
    fn long_pdf_preserves_inherited_fonts_order_and_page_locations() {
        let mut pdf = lopdf::Document::with_version("1.5");
        let root = pdf.new_object_id();
        let font = pdf.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let resources = pdf.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let mut drawing = b"BT /F1 12 Tf (Amount ) Tj ET\n".to_vec();
        drawing.extend(b"q 1 2 m 3 4 l S Q\n".repeat(10_000));
        drawing.extend_from_slice(br"BT /F1 12 Tf (42 \200) Tj ET");
        let mut shared = Stream::new(dictionary! {}, drawing);
        shared.compress().unwrap();
        let shared = pdf.add_object(shared);
        let mut kids = Vec::new();
        for n in 1..=120 {
            // A blank page must advance the locator, too.
            let stream = if n == 60 {
                String::new()
            } else {
                format!(r"BT /F1 12 Tf (Amount {n} \200) Tj ET")
            };
            let contents = if n == 42 || n == 43 {
                shared
            } else {
                pdf.add_object(Stream::new(dictionary! {}, stream.into_bytes()))
            };
            let id = pdf.add_object(dictionary! {
                "Type" => "Page", "Parent" => root, "Contents" => contents,
            });
            kids.push(Object::Reference(id));
        }
        pdf.set_object(
            root,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => 120,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => resources,
            },
        );
        let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        pdf.trailer.set("Root", catalog);
        let mut data = Vec::new();
        pdf.save_to(&mut data).unwrap();

        let doc = extract(&data, "", &AtomicBool::new(false)).unwrap();
        assert_eq!(doc.locations.page_starts.len(), 120);
        for (i, &start) in doc.locations.page_starts.iter().enumerate() {
            let end = doc
                .locations
                .page_starts
                .get(i + 1)
                .copied()
                .unwrap_or(doc.text.len());
            let page = doc.text[start..end].trim();
            let n = i + 1;
            if n == 60 {
                assert!(page.is_empty());
            } else {
                if matches!(n, 42 | 43) {
                    assert_eq!(page, "Amount \n42 €");
                } else {
                    assert_eq!(page, format!("Amount {n} €"));
                }
                assert_eq!(
                    doc.section().excerpt(start..start + 6).location,
                    format!("Page {n}")
                );
            }
        }
    }
}

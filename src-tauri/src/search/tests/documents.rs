use super::*;
use lopdf::{dictionary, Document, Stream};
use std::{fs, io::Write};

fn rule(field: &str, op: &str, value: &str) -> Rule {
    Rule {
        field: field.into(),
        op: op.into(),
        value: value.into(),
    }
}

fn request(root: &Path, value: &str) -> Query {
    let mut q = query(root.to_string_lossy().into());
    q.rules.push(rule("content", "contains", value));
    q
}

fn pdf(path: &Path, texts: &[&str]) {
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding"
    });
    let mut kids = vec![];
    for text in texts {
        let body = format!("BT /F1 14 Tf 30 500 Td ({text}) Tj ET");
        let content = doc.add_object(Stream::new(dictionary! {}, body.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "Resources" => dictionary! { "Font" => dictionary! {"F1" => font} },
            "MediaBox" => vec![0.into(),0.into(),595.into(),842.into()],
        });
        kids.push(page.into());
    }
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => texts.len() as i64
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", catalog);
    doc.compress();
    doc.save(path).unwrap();
}

#[test]
fn all_formats_emit_original_excerpts_and_locations() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    pdf(
        &root.join("other.PDF"),
        &["Title", "The ANNUAL Report arrived."],
    );
    let mut docx = zip::ZipWriter::new(fs::File::create(root.join("notes.docx")).unwrap());
    docx.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    docx.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
        <w:p><w:r><w:t>Title</w:t></w:r></w:p>
        <w:p><w:r><w:t>ANNU</w:t></w:r><w:r><w:t>AL Report</w:t></w:r></w:p>
        </w:body></w:document>"#).unwrap();
    docx.finish().unwrap();
    for ext in ["txt", "md", "markdown", "csv"] {
        fs::write(
            root.join(format!("budget.{ext}")),
            "Türkçe\n2026,ANNUAL Report,approved",
        )
        .unwrap();
    }
    fs::write(root.join("Annual report.png"), "ANNUAL Report").unwrap();
    let (rows, done) = collect(request(root, "annual report"));
    assert_eq!(done["warnings"], serde_json::json!([]));
    assert_eq!(rows.len(), 6, "{rows:?}");
    for row in rows {
        let location = match row["extension"].as_str().unwrap() {
            "PDF" => "Page 2",
            "docx" => "Paragraph 2",
            _ => "Line 2",
        };
        assert_eq!(row["match_count"], 1);
        let preview = &row["previews"][0];
        assert_eq!(preview["location"], location);
        assert_eq!(preview["hit"], "ANNUAL Report");
    }
}

#[test]
fn unreadable_and_unsupported_files_never_match_exclusions() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(root.join("good.txt"), "excerpt").unwrap();
    fs::write(root.join("image.jpg"), "excerpt").unwrap();
    fs::write(root.join("bad.docx"), "broken").unwrap();
    fs::write(root.join("bad.pdf"), "broken").unwrap();
    fs::write(root.join("binary.csv"), b"\0\xff").unwrap();
    pdf(&root.join("empty.pdf"), &[""]);
    fs::File::create(root.join("huge.txt"))
        .unwrap()
        .set_len(33 * 1024 * 1024)
        .unwrap();
    let mut q = request(root, "missing");
    q.rules[0].op = "not_contains".into();
    q.roots.push(q.roots[0].clone());
    let (rows, done) = collect(q);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "good.txt");
    assert!(rows[0].get("previews").is_none());
    assert_eq!(
        done["warnings"],
        serde_json::json!([
            "1 over document limits",
            "3 unreadable documents",
            "1 without readable text"
        ])
    );
}

#[test]
fn mixed_any_all_and_combined_scope_defer_io_and_preserve_name_hits() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(root.join("target.pdf"), "broken").unwrap();
    fs::write(root.join("other.txt"), "body target").unwrap();
    fs::write(root.join("third.csv"), "other").unwrap();
    let mut q = request(root, "target");
    q.rules.push(rule("extension", "equals", "txt"));
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(done["warnings"], serde_json::json!([]));
    q.rules[1] = rule("name", "contains", "target");
    q.any = true;
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 2);
    assert_eq!(done["warnings"], serde_json::json!([]));
    q.any = false;
    q.rules = vec![rule("name_or_content", "contains", "target")];
    q.calculate_folder_sizes = true;
    let (rows, done) = collect(q.clone());
    assert_eq!(done["warnings"], serde_json::json!([]));
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter().filter(|r| r.get("previews").is_some()).count(),
        1
    );
    q.rules.push(rule("content", "contains", "body"));
    assert_eq!(collect(q).0.len(), 1);
}

#[test]
fn unicode_rules_match_the_source_not_normalized_offsets() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(
        root.join("mixed.txt"),
        "I İ I\u{307} 😺\nKÂĞIT ve e\u{301}cole\nÖDEME\tTARİHİ",
    )
    .unwrap();
    let mut q = request(root, "kağıt");
    q.language = "tr".into();
    q.diacritics_sensitive = false;
    let (rows, _) = collect(q.clone());
    assert_eq!(rows[0]["previews"][0]["hit"], "KÂĞIT");
    q.rules[0].value = "ecole".into();
    assert_eq!(
        collect(q.clone()).0[0]["previews"][0]["hit"],
        "e\u{301}cole"
    );
    q.rules[0].value = "ödeme tarihi".into();
    assert_eq!(
        collect(q.clone()).0[0]["previews"][0]["hit"],
        "ÖDEME\tTARİHİ"
    );
    q.case_sensitive = true;
    assert!(collect(q).0.is_empty());
}

#[test]
fn document_operators_and_preview_limits() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(
        root.join("draft.md"),
        format!("partial C++\n2026 alpha\n{}", "word ".repeat(30)),
    )
    .unwrap();
    let mut q = request(root, "word");
    let rows = collect(q.clone()).0;
    assert_eq!(rows[0]["match_count"], 30);
    assert_eq!(rows[0]["previews"].as_array().unwrap().len(), 5);
    for (op, v, n) in [
        ("words", "art", 0),
        ("words", "C++ alpha", 1),
        ("contains_all", "alp art", 1),
        ("contains_any", "zebra, alpha", 1),
        ("contains", "C++ 2026", 1),
        ("regex", r"20\d\d", 1),
        ("not_regex", "zebra", 1),
        ("not_regex", "alpha", 0),
    ] {
        q.rules = vec![rule("content", op, v)];
        assert_eq!(collect(q.clone()).0.len(), n, "{op} {v}");
    }
    for (op, v) in [
        ("regex", "("),
        ("contains_any", ", "),
        ("equals", "a"),
        ("contains", "  "),
    ] {
        q.rules = vec![rule("content", op, v)];
        assert!(validate(&q).is_err());
    }
    q.rules = vec![rule("content", "contains", "word")];
    q.mode = "fast".into();
    assert!(validate(&q).is_err());
}

#[cfg(unix)]
#[test]
fn no_link_following_and_result_limit_is_applied_after_text_checks() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(root.join("real.txt"), "needle").unwrap();
    std::os::unix::fs::symlink(root.join("real.txt"), root.join("alias.txt")).unwrap();
    fs::write(root.join("other.txt"), "needle").unwrap();
    let mut q = request(root, "needle");
    assert_eq!(collect(q.clone()).0.len(), 2);
    q.result_limit = 1;
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(done["limited"], true);
    run(q, Arc::new(AtomicBool::new(true)), |done| {
        assert_eq!(done["cancelled"], true)
    });
}

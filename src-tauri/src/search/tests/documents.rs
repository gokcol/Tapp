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

#[test]
#[ignore = "creates temporary document sets for a release-mode benchmark"]
fn benchmark_documents() {
    fn measure(root: &Path, scenario: &str, expected: usize) {
        let q = request(root, "annual budget");
        let mut elapsed = Vec::new();
        let mut first = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let matcher = validate(&q).unwrap();
            let mut hits = 0;
            super::super::run(
                q.clone(),
                matcher,
                Arc::new(AtomicBool::new(false)),
                |event| match event {
                    SearchEvent::Batch { rows, .. } => {
                        if !rows.is_empty() && hits == 0 {
                            first.push(start.elapsed());
                        }
                        hits += rows.len();
                    }
                    SearchEvent::Done {
                        count,
                        skipped,
                        warnings,
                        ..
                    } => {
                        assert_eq!(count, expected);
                        assert_eq!(skipped, 0);
                        assert!(warnings.is_empty(), "{warnings:?}");
                    }
                },
            );
            elapsed.push(start.elapsed());
            assert_eq!(hits, expected);
        }
        elapsed.sort_unstable();
        first.sort_unstable();
        println!(
            "{scenario}: first {:?}, total {:?} (median of 5, {expected} results)",
            first[2], elapsed[2]
        );
    }
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let short = root.join("short");
    let long = root.join("long");
    let plain = root.join("plain");
    for path in [&short, &long, &plain] {
        fs::create_dir(path).unwrap();
    }
    let needle = "The annual budget is on file.";
    let mut pages = vec!["Summary of the financial year."; 800];
    pages[799] = needle;
    pdf(&long.join("large.pdf"), &pages);
    pdf(&short.join("original.pdf"), &[needle; 8]);
    let sample = fs::read(short.join("original.pdf")).unwrap();
    for i in 1..300 {
        fs::write(short.join(format!("{i}.pdf")), &sample).unwrap();
    }
    let text = "İstanbul – bilanço, sonuç ve maliyet. Résumé of the business year.\n".repeat(512);
    for i in 0..800 {
        let file = plain.join(format!("{i}.txt"));
        if i % 8 == 0 {
            fs::write(file, format!("{text}{needle}")).unwrap();
        } else {
            fs::write(file, &text).unwrap();
        }
    }
    measure(&short, "300 PDFs (8 pages each)", 300);
    measure(&long, "1 PDF (800 pages)", 1);
    measure(&plain, "800 multilingual text files", 100);
}

#[test]
fn parallel_reads_preserve_order_limit_and_first_result_delivery() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    for i in 0..37 {
        let ext = if i % 5 == 0 { "jpg" } else { "txt" };
        let name = if i % 5 == 0 { "needle" } else { "other" };
        fs::write(root.join(format!("{name}-{i}.{ext}")), "İZİN iİ needle").unwrap();
    }
    let mut q = request(root, "needle");
    q.rules[0].field = "name_or_content".into();
    q.result_limit = 23;
    let mut expected = query(root.to_string_lossy().into());
    expected.rules = vec![rule("kind", "equals", "file")];
    expected.result_limit = 23;
    let names = |rows: Vec<serde_json::Value>| {
        rows.into_iter()
            .map(|row| row["name"].clone())
            .collect::<Vec<_>>()
    };
    let expected = names(collect(expected).0);
    let mut rows = vec![];
    run(q, Arc::new(AtomicBool::new(false)), |event| {
        if let Some(batch) = event["rows"].as_array() {
            if rows.is_empty() && !batch.is_empty() {
                assert_eq!(batch.len(), 1);
            }
            for row in batch {
                if row["extension"] == "txt" {
                    assert_eq!(row["previews"][0]["hit"], "needle");
                }
                rows.push(row.clone());
            }
        }
    });
    assert_eq!(names(rows), expected);
}

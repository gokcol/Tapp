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
    assert_eq!(rows[0]["previews"].as_array().unwrap().len(), 1);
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

fn package_parts(path: &Path, parts: &[(&str, &str)]) {
    let mut file = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, body) in parts {
        file.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        file.write_all(body.as_bytes()).unwrap();
    }
    file.finish().unwrap();
}

#[test]
fn markup_excludes_script_style_attributes_and_external_entities() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("page.HTM"),r#"<p class="secret">Türk<b>çe</b> &amp; français</p><style>.secret</style><script>if (x < a) secret()</script>"#).unwrap();
    fs::write(
        root.join("data.xml"),
        "<r attr='secret'><a>Türkçe &amp; <![CDATA[français]]></a></r>",
    )
    .unwrap();
    fs::write(
        root.join("unsafe.xml"),
        "<!DOCTYPE a [<!ENTITY x SYSTEM 'file:///nowhere'>]><a>&x;</a>",
    )
    .unwrap();
    let (rows, done) = collect(request(root, "Türkçe & français"));
    assert_eq!(rows.len(), 2, "{done}");
    assert_eq!(done["warnings"][0], "1 unreadable documents");
    assert!(collect(request(root, "secret")).0.is_empty());
    let mut q = request(root, "secret");
    q.rules[0].op = "not_contains".into();
    assert_eq!(collect(q).0.len(), 2);
}

#[test]
fn sparse_cells_and_reordered_slides_have_precise_locations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    package_parts(
        &root.join("table.ods"),
        &[(
            "content.xml",
            r#"<doc><office:body><table:table table:name="R&amp;D">
        <table:table-row table:number-rows-repeated="98"/><table:table-row><table:table-cell table:number-columns-repeated="26"/>
        <table:table-cell><text:p>Report<text:s/>complete</text:p></table:table-cell></table:table-row>
        </table:table></office:body></doc>"#,
        )],
    );
    package_parts(
        &root.join("deck.pptx"),
        &[
            (
                "ppt/presentation.xml",
                r#"<p:presentation><p:sldIdLst><p:sldId r:id="s2"/><p:sldId r:id="s1"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="s1" Target="slides/slide1.xml"/><Relationship Id="s2" Target="slides/slide2.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/slide1.xml",
                "<a:p><a:t>Re</a:t><a:t>port complete</a:t></a:p>",
            ),
            ("ppt/slides/slide2.xml", "<p:sld/>"),
            (
                "ppt/slides/slide3.xml",
                "<a:p><a:t>Report complete</a:t></a:p>",
            ),
        ],
    );
    let (rows, done) = collect(request(root, "report complete"));
    assert_eq!(rows.len(), 2, "{done}");
    for row in rows {
        assert_eq!(row["match_count"], 1);
        assert_eq!(
            row["previews"][0]["location"],
            if row["extension"] == "ods" {
                "R&D · AA99"
            } else {
                "Slide 2"
            }
        );
    }
}

#[test]
fn hybrid_keeps_unindexed_files_and_treats_input_as_data() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("document.txt"), "alpha's / \"$() beta").unwrap();
    let mut q = request(dir.path(), "alpha's / \"$() beta");
    q.mode = "hybrid".into();
    assert_eq!(priority::term(&q).as_deref(), Some("alpha"));
    assert_eq!(
        priority::content_filter("Ödeme").as_deref(),
        Some(r#"System.Search.Contents:"Ödeme""#)
    );
    assert!(priority::content_filter("x • \" OR \"").is_none());
    assert_eq!(collect(q.clone()).0.len(), 1);
    q.rules[0].op = "not_contains".into();
    assert!(priority::term(&q).is_none());
    assert!(collect(q).0.is_empty());
}

#[test]
fn index_matches_direct_scan_and_refreshes_changes_without_stale_results() {
    let _guard = crate::matcher::content::local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    fs::create_dir(&root).unwrap();
    let db = dir.path().join("content.sqlite3");
    let text = root.join("invoice.txt");
    fs::write(&text, "CAFÉ\nAnnual report").unwrap();
    pdf(&root.join("first.pdf"), &["Annual report"]);
    let mut q = request(&root, "annual report");
    q.index_file = Some(db.clone());
    let expected = collect(q.clone()).0;
    assert!(!db.exists());
    q.local_index = true;
    let (first, done) = collect(q.clone());
    assert_eq!(first.len(), expected.len(), "{done}");
    assert!(db.exists());
    let (second, done) = collect(q.clone());
    assert_eq!(done["reused"], 2, "{done}");
    assert_eq!(
        first.iter().map(|r| &r["previews"]).collect::<Vec<_>>(),
        second.iter().map(|r| &r["previews"]).collect::<Vec<_>>()
    );
    for (op, value, expected) in [
        ("contains", "nnua", 2),
        ("contains", "unrelated", 0),
        ("regex", "report$", 1),
        ("contains_any", "fee,report", 2),
        ("not_contains", "café", 1),
    ] {
        let mut alt = q.clone();
        alt.rules[0] = rule("content", op, value);
        let (rows, done) = collect(alt);
        assert_eq!(rows.len(), expected, "{op}: {done}");
        assert_eq!(done["reused"], 2);
    }
    let mut alt = q.clone();
    alt.rules[0].value = "cafe".into();
    alt.diacritics_sensitive = false;
    assert_eq!(collect(alt).0.len(), 1);
    fs::write(text, "revised").unwrap();
    fs::remove_file(root.join("first.pdf")).unwrap();
    assert_eq!(collect(q.clone()).0.len(), 0);
    q.rules[0].value = "revised".into();
    let (rows, done) = collect(q);
    assert_eq!(rows.len(), 1);
    assert_eq!(done["reused"], 1);
    crate::matcher::content::local::clear(&db).unwrap();
    assert!(!db.exists());
}

#[test]
#[ignore = "release benchmark for first and repeated local index searches"]
fn benchmark_local_index() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    fs::create_dir(&root).unwrap();
    for i in 0..300 {
        let mut pages = ["Summary of the financial year."; 8];
        if i % 10 == 0 {
            pages[7] = "The annual budget is on file.";
        }
        pdf(&root.join(format!("{i}.pdf")), &pages);
    }
    let mut q = request(&root, "annual budget");
    q.index_file = Some(dir.path().join("db"));
    for (scenario, iterations) in [
        ("direct", 5),
        ("build", 1),
        ("repeated", 5),
        ("local", 5),
        ("local expression", 5),
    ] {
        if scenario == "local expression" {
            q.rules[0] = rule(
                "content",
                "expression",
                "(annual NEAR/3 budget) AND NOT draft",
            );
        }
        if scenario == "local" {
            crate::matcher::content::maintenance::build_fixture(
                q.index_file.as_ref().unwrap(),
                std::slice::from_ref(&root),
                q.policy.clone(),
            );
            q.mode = "local".into();
        }
        q.local_index = scenario != "direct";
        let mut times = vec![];
        for _ in 0..iterations {
            let start = Instant::now();
            let (rows, done) = collect(q.clone());
            times.push(start.elapsed());
            assert_eq!(rows.len(), 30, "{done}");
            assert_eq!(
                done["reused"],
                match scenario {
                    "repeated" => 300,
                    "local" | "local expression" => 30,
                    _ => 0,
                },
                "{done}"
            );
            assert_eq!(done["warnings"], serde_json::json!([]));
        }
        times.sort();
        eprintln!(
            "300 PDFs, 30 matches · {scenario}: {:?}",
            times[iterations / 2]
        );
    }
}

#[test]
#[ignore = "requires generated desktop fixtures and local OCR tools"]
fn desktop_formats() {
    let root = PathBuf::from(std::env::var_os("TAPP_FIXTURES").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let mut q = request(&root, "amber lantern");
    q.index_file = Some(dir.path().join("db"));
    q.local_index = true;
    q.ocr_language = "eng".into();
    let locations = [
        ("xls", "Balance · AA32"),
        ("xlsx", "Balance · AA32"),
        ("ods", "Balance · AA32"),
        ("ppt", "Slide 2"),
        ("pptx", "Slide 2"),
        ("odp", "Slide 2"),
        ("pdf", "Page 2 · OCR"),
        ("png", "Image · OCR"),
        ("doc", "Paragraph 1"),
        ("html", "Paragraph 1"),
        ("odt", "Paragraph 1"),
        ("txt", "Line 1"),
        ("xml", "Line 1"),
        ("rtf", "Line 2"),
        ("eml", "Line 3"),
        ("epub", "Chapter 2"),
        ("zip", "slides/sample.ppt · Slide 2"),
    ];
    for i in 0..2 {
        q.mode = "hybrid".into();
        let (rows, done) = collect(q.clone());
        let mut expected = std::collections::BTreeMap::from(locations);
        for row in &rows {
            let ext = row["extension"].as_str().unwrap();
            let location = expected
                .remove(ext)
                .unwrap_or_else(|| panic!("Unexpected {ext}"));
            assert_eq!(row["previews"][0]["location"], location, "{ext}");
            assert_eq!(row["match_count"], 1, "{ext}");
            if i == 1 {
                let report = discover(&q, std::slice::from_ref(row), "ask", "amber");
                assert_eq!(
                    report["answers"][0]["location"], location,
                    "{ext}: {report}"
                );
            }
        }
        eprintln!("{done}");
        assert!(expected.is_empty(), "Missing formats {expected:?}");
        assert_eq!(done["reused"], i * locations.len());
    }
}

#[test]
#[ignore = "TAPP_MODEL must point to the official optional multilingual model"]
fn semantic_scan_reuses_vectors_and_refreshes_edited_text() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixtures");
    fs::create_dir(&root).unwrap();
    let pack = PathBuf::from(std::env::var_os("TAPP_MODEL").unwrap());
    crate::matcher::content::semantic::install(
        &pack,
        &dir.path().join("multilingual-v1.tappmodel"),
    )
    .unwrap();
    let text = "Uçak bileti ve otel faturaları";
    for i in 0..300 {
        fs::write(
            root.join(format!("{i}.txt")),
            if i % 10 == 0 {
                text
            } else {
                "How to prune fruit trees in winter"
            },
        )
        .unwrap();
    }
    let mut q = request(&root, "seyahat masrafları");
    q.rules[0].op = "semantic".to_string();
    q.language = "tr".to_string();
    q.local_index = true;
    let db = dir.path().join("cache");
    q.index_file = Some(db.clone());
    for i in 0..2 {
        let start = Instant::now();
        let (rows, done) = collect(q.clone());
        eprintln!("300 documents, pass {i} {:?}, {done}", start.elapsed());
        assert_eq!(rows.len(), 30);
        assert!(rows[0]["similarity"].as_f64().unwrap() > 0.27);
        assert_eq!(rows[0]["previews"][0]["hit"], text);
        assert_eq!(done["reused"], 300 * i);
        let vectors: i64 = rusqlite::Connection::open(&db)
            .unwrap()
            .query_row("SELECT count(*) FROM passages_v1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(vectors, 300);
    }
    crate::matcher::content::maintenance::build_fixture(
        &db,
        std::slice::from_ref(&root),
        q.policy.clone(),
    );
    let mut snapshot = q.clone();
    snapshot.mode = "local".into();
    let mut times = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let (rows, done) = collect(snapshot.clone());
        times.push(start.elapsed());
        assert_eq!(rows.len(), 30);
        assert_eq!(done["reused"], 300);
    }
    times.sort();
    eprintln!(
        "300 documents, 30 semantic matches · local median {:?}",
        times[2]
    );
    fs::write(root.join("0.txt"), "How to prune fruit trees in winter").unwrap();
    assert_eq!(collect(q.clone()).0.len(), 29);
    q.rules.push(rule("content", "not_contains", "otel"));
    assert!(collect(q.clone()).0.is_empty());
    q.any = true;
    assert_eq!(collect(q).0.len(), 300);
}

#[test]
fn inspect_multiple_pdf_pages_by_hit_offset() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("many.pdf");
    pdf(&path, &["Tax tax tax tax tax", "Skipped", "Tax", "Tax"]);
    let mut q = request(d.path(), "tax");
    for op in ["contains", "expression"] {
        q.rules[0].op = op.into();
        let row = collect(q.clone()).0.remove(0);
        assert!(row.get("page_hits").is_none());
        assert_eq!(row["match_count"], 7);
        assert_eq!(row["previews"].as_array().unwrap().len(), 1);
        let file = serde_json::from_value(row).unwrap();
        let first = match_page(q.clone(), &file, 0, &AtomicBool::new(false)).unwrap();
        let first = serde_json::to_value(first).unwrap();
        assert_eq!(first["previews"].as_array().unwrap().len(), 5);
        assert_eq!(first["page_hits"], serde_json::json!({"1":0,"3":5,"4":6}));
        let batch = match_page(q.clone(), &file, 5, &AtomicBool::new(false)).unwrap();
        let batch = serde_json::to_value(batch).unwrap();
        assert_eq!(batch["page_hits"], serde_json::json!({"1":0,"3":5,"4":6}));
        assert_eq!(batch["previews"][0]["location"], "Page 3");
    }
}

#[test]
fn smart_topics_work_across_languages_and_obey_metadata_before_and_after_indexing() {
    let _guard = crate::matcher::content::local::TEST_INDEX.lock().unwrap();
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("docs");
    fs::create_dir(&root).unwrap();
    let topic = "information security audits conducted in Germany";
    for (name, text) in [
        ("english.txt", topic),
        ("de.txt", "Informationssicherheitsaudits in Deutschland"),
        ("tr.txt", "Almanya bilgi güvenliği denetimleri"),
        ("fr.txt", "Audits de sécurité de l’information en Allemagne"),
        (
            "es.txt",
            "Auditorías de seguridad de la información en Alemania",
        ),
        ("other.txt", "Pruning trees for the summer"),
        ("excluded.md", topic),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    let mut q = request(&root, topic);
    q.rules[0].op = "smart".into();
    q.rules.push(rule("extension", "equals", "txt"));
    q.rules.push(rule(
        "modified",
        "within",
        &format!("0,{}", millis(SystemTime::now()) + 2000),
    ));
    let db = d.path().join("db");
    for cached in [false, true] {
        if cached {
            crate::matcher::content::maintenance::build_fixture(
                &db,
                std::slice::from_ref(&root),
                q.policy.clone(),
            );
            q.index_file = Some(db.clone());
            q.local_index = true;
            q.mode = "local".into();
        }
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), 5, "{done} {rows:?}");
        assert_eq!(done["reused"], if cached { 5 + 1 } else { 0 });
        let en = rows.iter().find(|r| r["name"] == "english.txt").unwrap();
        assert_eq!(en["similarity"], 1.0);
        assert_eq!(en["previews"][0]["hit"], topic);
        assert!(rows
            .iter()
            .all(|r| r["extension"] == "txt" && r["similarity"].as_f64().unwrap() > 0.));
    }
}

#[test]
fn related_search_validates_the_seed_and_keeps_local_reads_inside_the_cache() {
    let _guard = crate::matcher::content::local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("docs");
    fs::create_dir(&root).unwrap();
    let seed = root.join("seed.txt");
    let copy = root.join("edited.md");
    let text =
        "Annual finance report for travel expenses across central Europe by rail and car in summer";
    fs::write(&seed, text).unwrap();
    fs::write(&copy, text.replace("summer", "winter")).unwrap();
    fs::write(
        root.join("unrelated.txt"),
        "The library opened an exhibition",
    )
    .unwrap();
    let mut q = query(root.to_str().unwrap().into());
    q.related = Some(entry(&seed, &seed.metadata().unwrap()));
    let db = dir.path().join("db");
    for local in [false, true] {
        if local {
            crate::matcher::content::maintenance::build_fixture(
                &db,
                std::slice::from_ref(&root),
                q.policy.clone(),
            );
            q.mode = "local".into();
            q.local_index = true;
            q.index_file = Some(db.clone());
        }
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), 1, "{done} {rows:?}");
        assert_eq!(rows[0]["name"], "edited.md");
        assert_eq!(rows[0]["similar_text"], true);
        assert!(rows[0]["previews"][0]["location"]
            .as_str()
            .unwrap()
            .starts_with("Similar text"));
    }
    fs::write(&seed, "A different document entirely").unwrap();
    assert!(validate(&q).is_err());
    q.related = Some(entry(&seed, &seed.metadata().unwrap()));
    assert!(validate(&q).unwrap_err().contains("cache"));
    q.mode = "thorough".into();
    q.local_index = false;
    let outside = dir.path().join("outside.txt");
    fs::write(&outside, text).unwrap();
    q.related = Some(entry(&outside, &outside.metadata().unwrap()));
    assert!(validate(&q).is_err());
    q.related = None;
    q.model = "custom".into();
    assert!(validate(&q).is_err());
}

#[test]
#[ignore = "requires both offline packs"]
fn benchmark_smart_ranking_and_related_files() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("docs");
    fs::create_dir(&root).unwrap();
    let topic = "car maintenance";
    let mut q = request(&root, topic);
    q.rules[0].op = "smart".into();
    for (src, dst) in [
        ("TAPP_MODEL", "multilingual-v1.tappmodel"),
        (
            "TAPP_PRECISION_MODEL",
            "multilingual-precision-v1.tappmodel",
        ),
    ] {
        let src = PathBuf::from(std::env::var_os(src).unwrap());
        fs::copy(src, d.path().join(dst)).unwrap();
    }
    for i in 0..300 {
        let text = match i % 10 {
            0 => topic,
            1 => "Automobile repairs and vehicle servicing",
            2 => "Fahrzeug Wartung",
            _ => "How to prune fruit trees in winter",
        };
        fs::write(root.join(format!("{i}.txt")), text).unwrap();
    }
    let db = d.path().join("db");
    crate::matcher::content::maintenance::build_fixture(
        &db,
        std::slice::from_ref(&root),
        q.policy.clone(),
    );
    q.index_file = Some(db.clone());
    q.local_index = true;
    q.mode = "local".into();
    for choice in ["compact", "precision"] {
        q.model = choice.into();
        let mut elapsed = vec![];
        for i in 0..6 {
            let start = Instant::now();
            let (rows, done) = collect(q.clone());
            if i > 0 {
                elapsed.push(start.elapsed())
            }
            assert_eq!(rows.len(), 90, "{done}");
            assert_eq!(done["reused"], 300);
            let score = |name: &str| {
                rows.iter().find(|r| r["name"] == name).unwrap()["similarity"]
                    .as_f64()
                    .unwrap()
            };
            assert!(score("0.txt") > score("1.txt") && score("0.txt") > score("2.txt"));
            assert!(rows.iter().any(|r| r["previews"][0]["location"]
                .as_str()
                .unwrap()
                .starts_with("Words + meaning")));
        }
        elapsed.sort();
        eprintln!(
            "300 documents, 90 Smart matches · {choice}: {:?}",
            elapsed[2]
        );
        let mut related = q.clone();
        let path = root.join("1.txt");
        related.related = Some(entry(&path, &path.metadata().unwrap()));
        related.rules.clear();
        let (rows, done) = collect(related);
        assert_eq!(
            rows.iter().filter(|r| r["similar_text"] == true).count(),
            29,
            "{done}"
        );
        assert!(rows.iter().any(|r| r["name"] == "0.txt"));
        assert!(rows.iter().all(|r| r["name"] != "1.txt"));
    }
}

fn discover(
    q: &Query,
    rows: &[serde_json::Value],
    operation: &str,
    question: &str,
) -> serde_json::Value {
    use crate::matcher::content::discovery;
    let result = discovery::run(
        q.clone(),
        serde_json::from_value(serde_json::json!(rows)).unwrap(),
        serde_json::from_value(serde_json::json!(operation)).unwrap(),
        question,
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    serde_json::to_value(result).unwrap()
}

#[test]
fn discovery_cites_pdf_pages_and_separate_archive_members() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let path = root.join("terms.pdf");
    pdf(&path, &["Payment terms", "Payment is due on 2027-06-14."]);
    let mut zip = zip::ZipWriter::new(fs::File::create(root.join("archive.zip")).unwrap());
    for (name, body) in [
        ("notes.txt", "Payment terms".as_bytes().to_vec()),
        ("June/terms.pdf", fs::read(path).unwrap()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&body).unwrap();
    }
    zip.finish().unwrap();
    let q = request(root, "Payment");
    let (rows, _) = collect(q.clone());
    assert_eq!(rows.len(), 2);
    let report = discover(&q, &rows, "ask", "When is payment due?");
    let answers = report["answers"].as_array().unwrap();
    assert_eq!(answers.len(), 2, "{report}");
    for hit in answers {
        let file = &rows[hit["file"].as_u64().unwrap() as usize];
        assert_eq!(
            hit["location"],
            if file["extension"] == "pdf" {
                "Page 2"
            } else {
                "June/terms.pdf · Page 2"
            }
        );
        assert!(hit["text"].as_str().unwrap().contains("2027-06-14"));
    }
    let summary = discover(&q, &rows, "summary", "");
    for doc in summary["documents"].as_array().unwrap() {
        assert_eq!(doc["dates"][0]["text"], "2027-06-14");
        assert!(doc["dates"][0]["location"]
            .as_str()
            .unwrap()
            .ends_with("Page 2"));
    }
}

#[test]
#[ignore = "optimized local document exploration benchmark"]
fn benchmark_discovery() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    for i in 0..256 {
        let text = format!(
            "Project {}.\nPayment is due on 2027-06-14.\n{}",
            i / 2,
            "The quarterly briefing for Alpine GmbH covers budget planning, travel and meetings.\n"
                .repeat(100)
        );
        fs::write(root.join(format!("{i}.txt")), text).unwrap();
    }
    let q = request(root, "Payment");
    let (rows, _) = collect(q.clone());
    assert_eq!(rows.len(), 256);
    for (op, n) in [
        ("ask", 12),
        ("summary", 12),
        ("compare", 2),
        ("duplicates", 256),
        ("exact", 256),
    ] {
        let mut times = Vec::new();
        for _ in 0..6 {
            let start = std::time::Instant::now();
            let report = discover(&q, &rows[..n], op, "When is payment due?");
            times.push(start.elapsed());
            assert_eq!(report["checked"], n);
            assert_eq!(report["warning_count"], 0);
            match op {
                "ask" => assert_eq!(report["answers"].as_array().unwrap().len(), n),
                "summary" => assert_eq!(report["documents"].as_array().unwrap().len(), n),
                "compare" => assert!(report["comparison"].is_object()),
                _ => assert_eq!(
                    report["groups"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|g| g["kind"] == "exact")
                        .count(),
                    128
                ),
            }
        }
        times.remove(0);
        times.sort();
        eprintln!("{op} {n} files, ~8 KiB each · median {:?}", times[2]);
    }
}

#[test]
#[ignore = "release comparison of peak memory and unindexed plain text search"]
fn benchmark_large_text() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("large.txt");
    let mut file = fs::File::create(&path).unwrap();
    // Generate incrementally so the fixture itself never inflates peak RSS.
    let block = "Quarterly status and project notes. ".repeat(1800);
    for _ in 0..192 {
        file.write_all(block.as_bytes()).unwrap();
    }
    file.write_all(b"Annual budget and ANNUAL budget.").unwrap();
    drop(file);
    let q = request(d.path(), "annual budget");
    let mut times = Vec::new();
    for i in 0..6 {
        let start = Instant::now();
        let (rows, done) = collect(q.clone());
        let elapsed = start.elapsed();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["match_count"], 2);
        assert_eq!(rows[0]["previews"][0]["hit"], "Annual budget");
        assert_eq!(done["warnings"], serde_json::json!([]));
        if i == 0 {
            println!(
                "{} bytes, first search {elapsed:?}",
                path.metadata().unwrap().len()
            );
        } else {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    println!("Repeated plain-text search median {:?}", times[2]);
}

#[test]
#[ignore = "release comparison of DOCX search"]
fn benchmark_docx() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    doc.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    doc.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#).unwrap();
    for _ in 0..500 {
        doc.write_all(
            "<w:p><w:r><w:t>İstanbul – Geschäftsbericht et résumé</w:t></w:r></w:p>".as_bytes(),
        )
        .unwrap();
    }
    doc.write_all(b"<w:p><w:r><w:t>Annual budget</w:t></w:r></w:p></w:body></w:document>")
        .unwrap();
    let data = doc.finish().unwrap().into_inner();
    for n in 0..100 {
        fs::write(dir.path().join(format!("{n}.docx")), &data).unwrap();
    }
    let q = request(dir.path(), "annual budget");
    let mut times = Vec::new();
    for i in 0..6 {
        let start = Instant::now();
        let (rows, done) = collect(q.clone());
        let elapsed = start.elapsed();
        assert_eq!(rows.len(), 100);
        assert!(rows
            .iter()
            .all(|r| r["previews"][0]["hit"] == "Annual budget" && r["match_count"] == 1));
        assert_eq!(done["warnings"], serde_json::json!([]));
        if i > 0 {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    println!("100 DOCX files, 501 paragraphs each, median {:?}", times[2]);
}

#[test]
fn document_cache_scope_preserves_hybrid_reads_and_local_filename_results() {
    use crate::matcher::content::{
        local, local::policy::DocumentCache, maintenance::build_fixture,
    };
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    let selected = root.join("Reports");
    let outside = root.join("Reports2");
    fs::create_dir_all(&selected).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(selected.join("inside.txt"), "annual report").unwrap();
    fs::write(outside.join("outside.txt"), "annual report").unwrap();
    let db = dir.path().join(local::FILE);
    let mut q = request(&root, "annual");
    q.mode = "hybrid".into();
    q.local_index = true;
    q.index_file = Some(db.clone());
    q.policy.document_cache = Some(DocumentCache::Off);
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 2);
    assert_eq!(done["reused"], 0);
    assert!(!db.exists());
    q.policy.document_cache = Some(DocumentCache::Folders {
        folders: vec![selected.to_string_lossy().into_owned()],
    });
    assert_eq!(collect(q.clone()).0.len(), 2);
    assert_eq!(local::stats(&db).0, 1);
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 2);
    assert_eq!(done["reused"], 1);
    // Previously cached rows outside the new scope must not produce Local hits.
    build_fixture(&db, &[root], Default::default());
    assert_eq!(local::stats(&db).0, 2);
    q.mode = "local".into();
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "inside.txt");
    assert!(done["warnings"].to_string().contains("Hybrid"));
    q.policy.document_cache = Some(DocumentCache::Off);
    let (rows, done) = collect(q.clone());
    assert!(rows.is_empty());
    assert!(done["warnings"].to_string().contains("Hybrid"));
    q.rules[0] = rule("name_or_content", "contains", "outside");
    assert_eq!(collect(q.clone()).0[0]["name"], "outside.txt");
    q.rules[0] = rule("extension", "equals", "txt");
    let (rows, done) = collect(q);
    assert_eq!(rows.len(), 2);
    assert_eq!(done["warnings"], serde_json::json!([]));
}

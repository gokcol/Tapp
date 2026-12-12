use super::*;
use crate::matcher::content::maintenance::build_fixture;
use std::fs;

fn query(root: &Path) -> Query {
    serde_json::from_value(serde_json::json!({
        "roots": [root], "mode": "hybrid", "rules": [], "max_depth": 100,
        "any": false, "hidden": false, "packages": false, "case_sensitive": false
    }))
    .unwrap()
}

fn target(path: &Path) -> Target {
    let entry = search::entry(path, &path.metadata().unwrap());
    Target {
        path: entry.path,
        size: entry.size,
        modified: entry.modified,
    }
}

fn write(root: &Path, name: &str, bytes: impl AsRef<[u8]>) -> Target {
    let path = root.join(name);
    fs::write(&path, bytes).unwrap();
    target(&path)
}

fn inspect(q: Query, files: Vec<Target>, op: Operation, question: &str) -> Report {
    run(q, files, op, question, &AtomicBool::new(false), |_, _| {}).unwrap()
}

#[test]
fn summary_quotes_only_selected_documents_and_marks_source_lines() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "ignored.txt",
        "Unselected Corporation made a bid on 2027-05-01.",
    );
    let body = "Project notes\n\nLuna GmbH approved the budget on 2027-05-08.";
    let chosen = write(root, "minutes.txt", body);
    let report = inspect(query(root), vec![chosen], Operation::Summary, "");
    assert_eq!((report.checked, report.warning_count), (1, 0));
    assert_eq!(report.documents.len(), 1);
    let brief = &report.documents[0];
    assert_eq!(brief.file, 0);
    assert!(brief.summary.iter().any(|c| c.text.contains("budget")));
    assert!(!brief.keywords.is_empty());
    assert_eq!(brief.organizations[0].text, "Luna GmbH");
    assert_eq!(brief.dates[0].text, "2027-05-08");
    assert_eq!(brief.dates[0].location, "Line 3");
    for cite in brief
        .summary
        .iter()
        .chain(&brief.keywords)
        .chain(&brief.dates)
        .chain(&brief.organizations)
    {
        assert_eq!(cite.file, 0);
        assert!(body.contains(&cite.text));
    }
}

#[test]
fn question_returns_verbatim_evidence_or_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "travel.txt", "Our train departs on 2027-05-03.");
    let line = "Atlas payment is due on 2027-06-12.";
    write(root, "invoice.txt", format!("Invoice\n{line}"));
    let ask = |question| {
        inspect(
            query(root),
            vec![
                target(&root.join("travel.txt")),
                target(&root.join("invoice.txt")),
            ],
            Operation::Ask,
            question,
        )
    };
    let report = ask("When is the Atlas payment due?");
    assert_eq!(report.checked, 2);
    assert_eq!(report.answers.len(), 1);
    let answer = &report.answers[0];
    assert_eq!(
        (answer.file, answer.location.as_str(), answer.text.as_str()),
        (1, "Line 2", line)
    );
    assert!(ask("Who designed the telescope?").answers.is_empty());
}

#[test]
fn comparison_respects_selection_order_and_pairs_the_changed_lines() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let left = write(root, "z.txt", "Budget\nFee €20\nTaxes\nLegacy\nTotal");
    let right = write(root, "a.txt", "Budget\nSurcharge\nFee €25\nTaxes\nTotal");
    let report = inspect(query(root), vec![left, right], Operation::Compare, "");
    let cmp = report.comparison.unwrap();
    assert_eq!((cmp.added, cmp.removed, cmp.changed), (1, 1, 1));
    assert!(!cmp.truncated);
    assert_eq!(cmp.changes.len(), 3);
    let (before, after) = &cmp.changes[1];
    let (a, b) = (before.as_ref().unwrap(), after.as_ref().unwrap());
    assert_eq!(
        (a.file, a.location.as_str(), a.text.as_str()),
        (0, "Line 2", "Fee €20")
    );
    assert_eq!(
        (b.file, b.location.as_str(), b.text.as_str()),
        (1, "Line 3", "Fee €25")
    );
}

#[test]
fn exact_groups_require_equal_bytes_even_for_unsupported_formats() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = write(root, "a.bin", [0, 1, 255]);
    let b = write(root, "b.bin", [0, 2, 255]);
    let c = write(root, "c.bin", [0, 1, 255]);
    let d = write(root, "d.bin", [0, 1]);
    let report = inspect(query(root), vec![a, b, c, d], Operation::Exact, "");
    assert_eq!((report.checked, report.warning_count), (4, 0));
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].kind, "exact");
    assert_eq!(report.groups[0].files, [0, 2]);
}

#[test]
fn similar_documents_are_separate_from_byte_identical_copies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = "The annual report lists seven regional offices in Germany.";
    let a = write(root, "report.txt", original);
    let b = write(root, "copy.txt", original);
    let c = write(root, "update.txt", original.replace("seven", "eight"));
    let d = write(
        root,
        "other.txt",
        "Clouds are gathering over the Pacific Ocean.",
    );
    let report = inspect(query(root), vec![a, b, c, d], Operation::Duplicates, "");
    assert_eq!(report.groups.len(), 2);
    assert_eq!(report.groups[0].kind, "exact");
    assert_eq!(report.groups[0].files, [0, 1]);
    assert_eq!(report.groups[1].kind, "similar");
    assert_eq!(report.groups[1].files, [0, 2]);
    assert!(report.groups[1].score < 1.0);
}

#[test]
fn changed_or_outside_files_are_skipped_without_renumbering_citations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Selected");
    fs::create_dir(&root).unwrap();
    let outside = write(dir.path(), "outside.txt", "Outside the selected folder.");
    let stale = write(&root, "changed.txt", "First revision.");
    fs::write(&stale.path, "A longer second revision.").unwrap();
    let ok = write(&root, "ok.txt", "Selected document remains unchanged.");
    let report = inspect(
        query(&root),
        vec![outside, stale, ok],
        Operation::Summary,
        "",
    );
    assert_eq!((report.checked, report.warning_count), (1, 2));
    assert_eq!(report.warnings, [(0, STALE), (1, STALE)]);
    assert_eq!(report.documents.len(), 1);
    assert_eq!(report.documents[0].summary[0].file, 2);
}

#[test]
fn local_cache_miss_does_not_fall_back_to_disk() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Work");
    fs::create_dir(&root).unwrap();
    let db = dir.path().join(local::FILE);
    let mut q = query(&root);
    q.local_index = true;
    q.mode = "local".into();
    q.index_file = Some(db.clone());
    let cached = write(&root, "indexed.txt", "Existing cached invoice.");
    build_fixture(&db, std::slice::from_ref(&root), q.policy.clone());
    let new = write(&root, "new.txt", "This invoice was created after indexing.");
    let report = inspect(q, vec![new, cached], Operation::Summary, "");
    assert_eq!((report.checked, report.warning_count), (1, 1));
    assert_eq!(report.warnings[0].0, 0);
    assert!(report.warnings[0].1.contains("cache"));
    assert_eq!(report.documents.len(), 1);
    assert_eq!(report.documents[0].file, 1);
    assert_eq!(
        report.documents[0].summary[0].text,
        "Existing cached invoice."
    );
}

#[test]
fn invalid_selections_and_questions_do_not_trigger_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("notes.txt");
    fs::write(&path, "Quarterly budget.").unwrap();
    let reject = |op, count, question: &str| {
        let files = (0..count).map(|_| target(&path)).collect();
        let result = run(
            query(root),
            files,
            op,
            question,
            &AtomicBool::new(false),
            |_, _| panic!("invalid request reached file processing"),
        );
        assert!(result.is_err());
    };
    reject(Operation::Summary, 0, "");
    reject(Operation::Summary, 13, "");
    reject(Operation::Ask, 1, "  ");
    reject(Operation::Ask, 1, &"É".repeat(501));
    reject(Operation::Compare, 1, "");
    reject(Operation::Duplicates, 257, "");
    reject(Operation::Exact, 1, "");
}

#[test]
fn cancellation_during_a_selection_discards_partial_results() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = write(root, "first.txt", "First report.");
    let b = write(root, "second.txt", "Second report.");
    let cancel = AtomicBool::new(false);
    let result = run(
        query(root),
        vec![a, b],
        Operation::Summary,
        "",
        &cancel,
        |i, total| {
            assert_eq!(total, 2);
            if i == 1 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    assert_eq!(result.err().as_deref(), Some("cancelled"));
}

#[test]
fn windows_smoke_fixture_finds_the_cited_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = write(
        root,
        "Project notes.txt",
        "Design review\r\nUse an amber lantern for the opening scene.\r\nReview\r\n",
    );
    let report = inspect(
        query(root),
        vec![file],
        Operation::Ask,
        "What is used for the opening scene?",
    );
    assert_eq!(report.answers.len(), 1);
    assert_eq!(report.answers[0].location, "Line 2");
}

#[test]
fn long_utf8_line_keeps_word_boundaries_and_correct_line_numbers() {
    let body = format!(
        "{}\n\n  Payment is due on 2027-07-30.",
        "çğödeme ".repeat(1700)
    );
    let doc = Document {
        text: body,
        locations: Default::default(),
    };
    let source = Source::new(0, &doc);
    let cancel = AtomicBool::new(false);
    for p in source.passages(&cancel) {
        assert_eq!(&doc.text[p.offset..p.offset + p.text.len()], p.text);
        if p.text.starts_with("Payment") {
            assert_eq!(
                source
                    .cite(Span {
                        start: p.offset,
                        end: p.offset + 7
                    })
                    .location,
                "Line 3"
            );
        } else {
            assert!(p.text.split_whitespace().all(|word| word == "çğödeme"));
        }
    }
}

#[cfg(unix)]
#[test]
fn revalidate_subfolder_moved_between_two_reads() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("inside");
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let files = vec![
        write(&sub, "a.txt", "First selected document."),
        write(&sub, "b.txt", "Another document."),
    ];
    let report = run(
        query(&root),
        files,
        Operation::Summary,
        "",
        &AtomicBool::new(false),
        |i, _| {
            if i == 1 {
                let other = dir.path().join("outside");
                fs::rename(&sub, &other).unwrap();
                symlink(other, &sub).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(report.checked, 1);
    assert_eq!(report.warnings, [(1, STALE)]);
}

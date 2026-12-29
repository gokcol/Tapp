use super::*;

#[test]
fn hybrid_and_direct_walk_agree_with_or_without_an_index() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let child = root.join("child");
    std::fs::create_dir(&child).unwrap();
    for i in 0..48 {
        let file = if i % 2 == 0 { root } else { &child };
        std::fs::write(file.join(format!("file {i}.PDF")), "hello").unwrap();
    }
    std::fs::write(root.join("tiny.pdf"), "x").unwrap();
    std::fs::write(root.join(".hidden.PDF"), "hello").unwrap();
    std::fs::write(root.join("wrong.txt"), "hello").unwrap();
    let mut q = query(root.to_string_lossy().into_owned());
    q.roots.push(child.to_string_lossy().into_owned());
    for (field, op, value) in [("extension", "equals", "pdf"), ("size", "greater", "4")] {
        q.rules.push(Rule {
            field: field.into(),
            op: op.into(),
            value: value.into(),
        });
    }
    let paths = |query| {
        let (rows, done) = collect(query);
        let count = rows.len();
        let paths: HashSet<_> = rows
            .iter()
            .map(|row| row["path"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(count, paths.len());
        assert_eq!(done["count"], count);
        (paths, done)
    };
    let (expected, _) = paths(q.clone());
    assert_eq!(expected.len(), 48);
    q.mode = "hybrid".into();
    assert_eq!(paths(q.clone()).0, expected);
    q.result_limit = 3;
    let (limited, done) = paths(q);
    assert_eq!(limited.len(), 3);
    assert!(limited.is_subset(&expected));
    assert_eq!(done["limited"], true);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "release-mode comparison with a deliberately slow OS provider"]
fn benchmark_hybrid() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("tapp-test-slow-index");
    std::fs::create_dir(&root).unwrap();
    for i in 0..4096 {
        let ext = if i % 16 == 0 { "PDF" } else { "txt" };
        std::fs::write(root.join(format!("Document {i}.{ext}")), b"example").unwrap();
    }
    let mut q = query(root.to_string_lossy().into_owned());
    q.rules.push(Rule {
        field: "extension".into(),
        op: "equals".into(),
        value: "pdf".into(),
    });
    q.mode = "hybrid".into();
    let mut first = Vec::new();
    let mut total = Vec::new();
    for _ in 0..5 {
        let mut paths = HashSet::new();
        let mut finished = false;
        let start = Instant::now();
        super::super::run(
            q.clone(),
            validate(&q).unwrap(),
            Arc::new(AtomicBool::new(false)),
            |event| match event {
                SearchEvent::Batch { rows, .. } => {
                    if paths.is_empty() && !rows.is_empty() {
                        first.push(start.elapsed());
                    }
                    for row in rows {
                        assert_eq!(row.extension, "PDF");
                        assert!(paths.insert(row.path.clone()));
                    }
                }
                SearchEvent::Done { count, skipped, .. } => {
                    total.push(start.elapsed());
                    assert_eq!(count, 256);
                    assert_eq!(skipped, 0);
                    finished = true;
                }
            },
        );
        assert!(finished);
        assert_eq!(paths.len(), 256);
        // Keep a deliberately slow test worker from overlapping the next run.
        std::thread::sleep(Duration::from_millis(275).saturating_sub(start.elapsed()));
    }
    first.sort_unstable();
    total.sort_unstable();
    println!(
        "Hybrid, 250 ms simulated index delay (256 hits / 4096 files): median first {:?}, complete {:?}",
        first[2], total[2]
    );
}

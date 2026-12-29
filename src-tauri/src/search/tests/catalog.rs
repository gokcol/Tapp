use super::*;
use crate::matcher::content::{local, maintenance::build_fixture};
use std::fs;

fn setup(root: &Path, db: &Path) -> Query {
    let mut q = query(root.to_string_lossy().into_owned());
    q.local_index = true;
    q.index_file = Some(db.into());
    q.mode = "local".into();
    q
}
fn rule(field: &str, op: &str, value: &str) -> Rule {
    Rule {
        field: field.into(),
        op: op.into(),
        value: value.into(),
    }
}

#[test]
fn catalog_queries_revalidate_hits_and_obey_filters() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Work");
    let db = dir.path().join(local::FILE);
    for name in ["build", "sub", ".secret"] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    for file in [
        "Café.txt",
        "sub/notes.TXT",
        "build/no.txt",
        "one.tmp",
        ".secret/hidden.txt",
    ] {
        fs::write(root.join(file), "the copper lantern").unwrap();
    }
    let mut q = setup(&root, &db);
    assert!(validate(&q).is_err());
    q.policy.patterns = "*.tmp".into();
    q.policy.folders = "build".into();
    build_fixture(&db, std::slice::from_ref(&root), q.policy.clone());
    let (documents, _, entries, _) = local::stats(&db);
    assert_eq!((documents, entries), (2, 4));
    for (field, op, value, n) in [
        ("name", "contains", "NOTE", 1),
        ("name", "contains", "cafe\u{301}", 1),
        ("extension", "equals", "tXt", 2),
        ("name", "glob", "*.txt", 2),
        ("kind", "equals", "folder", 2),
        ("size", "equals", "18", 2),
        ("modified", "after", "1", 4),
        ("content", "contains", "copper lantern", 2),
        ("name_or_content", "contains", "notes", 1),
        ("content", "contains", "absent", 0),
    ] {
        q.rules = vec![rule(field, op, value)];
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), n, "{field} {value}: {done}");
        assert_eq!(done["warnings"], serde_json::json!([]));
    }
    q.rules = vec![rule("content", "contains", "co")];
    assert_eq!(collect(q.clone()).0.len(), 2);
    fs::write(root.join("sub/notes.TXT"), "a different copper lantern").unwrap();
    assert_eq!(collect(q.clone()).0.len(), 1, "stale text is not read");
    q.rules = vec![rule("content", "contains", "different")];
    assert!(collect(q.clone()).0.is_empty(), "no fallback scan in Local");
    q.rules = vec![
        rule("name", "contains", "notes"),
        rule("name", "contains", "Café"),
    ];
    q.any = true;
    assert_eq!(collect(q.clone()).0.len(), 2);
    q.max_depth = 1;
    assert_eq!(collect(q.clone()).0.len(), 1);
    fs::remove_file(root.join("Café.txt")).unwrap();
    assert!(collect(q.clone()).0.is_empty());
    q.rules = vec![rule("extension", "equals", "txt")];
    fs::write(root.join("new.txt"), "new record").unwrap();
    assert!(collect(q.clone()).0.is_empty());
    build_fixture(&db, &[root], q.policy);
    q.policy = Default::default();
    assert_eq!(collect(q).0.len(), 1);
}

#[test]
#[ignore = "release benchmark creates 100k or one million real temporary files"]
fn benchmark_catalog() {
    let count = std::env::var("TAPP_BENCH_FILES")
        .unwrap_or_else(|_| "100000".into())
        .parse::<usize>()
        .unwrap();
    assert!(matches!(count, 100000 | 1000000));
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Work");
    let db = d.path().join(local::FILE);
    for i in 0..count / 1000 {
        let folder = root.join(format!("Project-{i:04}"));
        fs::create_dir_all(&folder).unwrap();
        for j in 0..1000 {
            let ext = if j == 0 { "raw" } else { "bin" };
            fs::File::create(folder.join(format!("Report-{i:04}-{j:04}.{ext}"))).unwrap();
        }
    }
    let mut q = setup(&root, &db);
    q.policy.storage_mib = 2048;
    let begin = Instant::now();
    build_fixture(&db, std::slice::from_ref(&root), q.policy.clone());
    let (_, size, entries, _) = local::stats(&db);
    assert_eq!(entries as usize, count + count / 1000 + 1);
    eprintln!(
        "{count} files indexed in {:?}, {} MiB",
        begin.elapsed(),
        size / 1048576
    );
    for (field, op, value, n) in [
        ("name", "contains", "Report-0042-0042", 1),
        ("name", "contains", "XYZ-no-hit", 0),
        ("extension", "equals", "raw", count / 1000),
        ("kind", "equals", "folder", count / 1000 + 1),
    ] {
        q.rules = vec![rule(field, op, value)];
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let mut found = 0;
            let matcher = validate(&q).unwrap();
            super::super::run(
                q.clone(),
                matcher,
                Arc::new(AtomicBool::new(false)),
                |event| {
                    if let SearchEvent::Done {
                        count, warnings, ..
                    } = &event
                    {
                        assert!(warnings.is_empty(), "{warnings:?}");
                        found = *count;
                    }
                    std::hint::black_box(serde_json::to_vec(&event).unwrap());
                },
            );
            assert_eq!(found, n);
            times.push(start.elapsed());
        }
        times.sort();
        eprintln!("{field} ({n} results) median {:?}", times[2]);
    }
}

#[test]
fn locked_or_unreadable_index_is_distinct_from_a_missing_preview() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Work");
    fs::create_dir(&root).unwrap();
    let db = temp.path().join(local::FILE);
    let mut q = setup(&root, &db);
    q.live_preview = true;
    let cancel = AtomicBool::new(false);
    let check = || local::catalog::check_ready(&q, &cancel);
    assert!(check().unwrap_err().contains("Press Enter"));
    assert!(!db.exists(), "A preview must never create a missing index");
    build_fixture(&db, &[root], q.policy.clone());
    let writer = rusqlite::Connection::open(&db).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(check().unwrap_err().contains("temporarily unavailable"));
    cancel.store(true, Ordering::Relaxed);
    assert!(check().unwrap_err().contains("cancelled"));
    cancel.store(false, Ordering::Relaxed);
    writer.execute_batch("ROLLBACK").unwrap();
    check().unwrap();
    writer.execute_batch("DROP TABLE scopes").unwrap();
    assert!(check().unwrap_err().contains("Cannot read"));
}

#[test]
fn nested_local_queries_use_the_catalog_boundary_and_relative_depth() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("Work");
    let other = dir.path().join("Elsewhere");
    let db = dir.path().join(local::FILE);
    let reports = work.join("Dept").join("Reports_%");
    let archive = reports.join("Archive");
    let invoices = other.join("Invoices");
    for folder in [
        reports.clone(),
        archive.clone(),
        reports.with_file_name("Reports_%2"),
        reports.with_file_name("Reports_%!"),
        reports.with_file_name("Reports_X"),
        reports.join(".secret"),
        invoices.clone(),
    ] {
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("lantern.txt"), "copper lantern").unwrap();
    }
    build_fixture(&db, &[work.clone(), other], Default::default());
    let mut q = setup(&reports, &db);
    let file = reports.join("lantern.txt");
    q.max_depth = 1;
    for (field, value) in [
        ("name", "lantern"),
        ("content", "copper"),
        ("content", "co"),
        ("name_or_content", "copper"),
    ] {
        q.rules = vec![rule(field, "contains", value)];
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), 1, "{field} {value} {done}");
        assert_eq!(rows[0]["path"], file.to_str().unwrap());
        assert_eq!(done["warnings"], serde_json::json!([]));
    }
    q.rules = vec![rule("kind", "equals", "folder")];
    assert_eq!(collect(q.clone()).0.len(), 2); // The requested folder and Archive.
    q.max_depth = 2;
    q.rules = vec![rule("content", "contains", "copper")];
    assert_eq!(collect(q.clone()).0.len(), 2);
    q.roots.push(invoices.to_string_lossy().into_owned());
    assert_eq!(collect(q.clone()).0.len(), 3);
    q.policy.excluded_paths = vec![archive.to_string_lossy().into_owned()];
    assert_eq!(collect(q.clone()).0.len(), 2);
    fs::write(&file, "changed after indexing").unwrap();
    assert_eq!(collect(q.clone()).0.len(), 1);
    q.policy.excluded_paths.clear();
    for missing in [
        reports.join(".secret"),
        work.join("new folder"),
        dir.path().join("Work2"),
    ] {
        fs::create_dir_all(&missing).unwrap();
        let mut invalid = q.clone();
        invalid.roots.push(missing.to_string_lossy().into_owned());
        assert!(validate(&invalid).is_err());
    }
    q.policy.folders = "Dept".into();
    assert!(validate(&q).is_err());
}

#[test]
fn nested_local_pages_skip_siblings_and_resume_after_the_last_path() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(local::FILE);
    let root = dir.path().join("Work");
    let child = root.join("Reports");
    fs::create_dir_all(&child).unwrap();
    for n in 0..520 {
        fs::write(child.join(format!("hit-{n:03}.txt")), "blue notebook").unwrap();
    }
    fs::write(root.join("hit-000.txt"), "blue notebook").unwrap();
    build_fixture(&db, &[root], Default::default());
    let mut q = setup(&child, &db);
    for (field, op, value) in [
        ("extension", "equals", "txt"),
        ("name", "contains", "hit"),
        ("content", "contains", "blue"),
        ("content", "contains", "no"),
    ] {
        q.rules = vec![rule(field, op, value)];
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), 520, "{field} {value} {done}");
        let names: HashSet<_> = rows.iter().map(|r| r["path"].as_str().unwrap()).collect();
        assert_eq!(names.len(), 520);
        assert!(names.iter().all(|p| Path::new(p).starts_with(&child)));
    }
}

#[cfg(unix)]
#[test]
fn nested_local_refuses_an_intermediate_symlink_after_indexing() {
    use std::os::unix::fs::symlink;
    let _guard = local::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(local::FILE);
    let root = dir.path().join("Work");
    let parent = root.join("Reports");
    let child = parent.join("Archive");
    fs::create_dir_all(&child).unwrap();
    build_fixture(&db, &[root], Default::default());
    let q = setup(&child, &db);
    assert!(validate(&q).is_ok());
    let outside = dir.path().join("Outside");
    fs::rename(&parent, &outside).unwrap();
    symlink(&outside, &parent).unwrap();
    assert!(validate(&q).is_err());
}

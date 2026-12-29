use super::*;
use crate::{
    matcher::content::maintenance::build_fixture,
    search::{run, validate, SearchEvent},
};
use std::{fs, sync::Arc, time::Instant};

// Isolate page selection from filesystem checks, matching and UI rendering.
#[test]
#[ignore = "release benchmark creates a synthetic 20,000-row filename catalog"]
fn benchmark_catalog_paging() {
    let _guard = TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(FILE);
    let mut q: Query = serde_json::from_value(serde_json::json!({
        "roots": [dir.path()], "local_index": true, "mode":"local", "any":false,
        "hidden":false, "packages":false, "case_sensitive":false, "max_depth":100,
        "rules":[{"field":"size","op":"greater","value":"0"}]
    }))
    .unwrap();
    q.index_file = Some(db.clone());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(catalog::SCHEMA).unwrap();
    conn.execute(
        "INSERT INTO scopes(id,root,generation,ready,entries) VALUES(1,?,1,1,20000)",
        [&q.roots[0]],
    )
    .unwrap();
    let prefix = dir.path().join("item-").to_string_lossy().into_owned();
    conn.execute(
        "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<20000)
         INSERT INTO files(id,scope,path,depth,ext,kind,size,generation)
         SELECT x,1,? || x,1,'','file',x,1 FROM n",
        [&prefix],
    )
    .unwrap();
    drop(conn);
    let mut samples = Vec::new();
    for i in 0..6 {
        let start = Instant::now();
        let mut paths = vec![];
        catalog::read(&q, &Arc::new(AtomicBool::new(false)), |_, path| {
            paths.push(path.to_owned());
            true
        })
        .unwrap();
        let elapsed = start.elapsed();
        assert_eq!(paths.len(), 20000);
        for (j, path) in paths.iter().enumerate() {
            assert_eq!(path, Path::new(&format!("{prefix}{}", j + 1)));
        }
        if i > 0 {
            samples.push(elapsed);
        }
    }
    samples.sort();
    eprintln!(
        "20,000-row catalog, size > 0 (SQLite page selection only): {:?}",
        samples[2]
    );
}

#[test]
#[ignore = "release benchmark creates 4,000 synthetic text documents"]
fn benchmark_selective_local() {
    let _guard = TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("files");
    fs::create_dir(&root).unwrap();
    for n in 0..4000 {
        let topic = if n % 100 == 0 { "atlas" } else { "general" };
        let path = root.join(format!("international-{topic}-{n:04}.txt"));
        fs::write(path, format!("International {topic} report number {n}")).unwrap();
    }
    let db = dir.path().join(FILE);
    build_fixture(&db, std::slice::from_ref(&root), Default::default());
    assert_eq!(stats(&db).0, 4000);
    for (field, op, value) in [
        ("content", "contains", "international atlas"),
        ("name", "contains_all", "international atlas"),
        ("content", "contains", "atlas"),
    ] {
        let mut q: Query = serde_json::from_value(serde_json::json!({
            "roots": [root], "local_index": true, "mode":"local", "any":false,
            "hidden":false, "packages":false, "case_sensitive":false, "max_depth":100,
            "rules":[{"field":field,"op":op,"value":value}]
        }))
        .unwrap();
        q.index_file = Some(db.clone());
        let mut samples = Vec::new();
        for i in 0..6 {
            let start = Instant::now();
            let matcher = validate(&q).unwrap();
            let mut checked = None;
            let mut names = Vec::new();
            run(
                q.clone(),
                matcher,
                Arc::new(AtomicBool::new(false)),
                |event| {
                    if let SearchEvent::Batch { rows, .. } = &event {
                        names.extend(rows.iter().map(|r| r.name.clone()));
                    }
                    if let SearchEvent::Done {
                        scanned, warnings, ..
                    } = event
                    {
                        assert!(warnings.is_empty(), "{warnings:?}");
                        checked = Some(scanned);
                    }
                },
            );
            let elapsed = start.elapsed();
            names.sort();
            let expected: Vec<_> = (0..4000)
                .step_by(100)
                .map(|n| format!("international-atlas-{n:04}.txt"))
                .collect();
            assert_eq!(names, expected);
            if i > 0 {
                samples.push((elapsed, checked.unwrap()));
            }
        }
        samples.sort();
        eprintln!(
            "Local {field} {op} '{value}', 40/4000 matches: {:?}, {} checked",
            samples[2].0, samples[2].1
        );
    }
}

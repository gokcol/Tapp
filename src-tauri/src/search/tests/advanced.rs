use super::*;
use crate::matcher::content::{local, maintenance::build_fixture};
use std::{fs, io::Write};

fn make_query(root: &Path, expr: &str) -> Query {
    let mut q = query(root.to_str().unwrap().to_owned());
    q.rules.push(Rule {
        field: "content".into(),
        op: "expression".into(),
        value: expr.into(),
    });
    q
}

fn zip_file(path: &Path, entries: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, body) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn zip_members_are_isolated_and_reusable() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("work");
    fs::create_dir(&root).unwrap();
    zip_file(
        &root.join("team.zip"),
        &[
            ("design/summary.md", "Alpha annual report"),
            ("notes.txt", "Beta tax report"),
            ("notes/plan.json", r#"{"client":"Zürich"}"#),
            ("draft.zip", "confidential"),
            ("../outside.txt", "confidential"),
            (".private.txt", "confidential"),
            ("__MACOSX/link.txt", "confidential"),
        ],
    );
    let mut q = make_query(&root, "alpha AND beta");
    let db = d.path().join(local::FILE);
    build_fixture(&db, std::slice::from_ref(&root), q.policy.clone());
    assert_eq!(local::stats(&db).0, 1);
    for mode in ["thorough", "local"] {
        q.mode = mode.into();
        q.local_index = mode == "local";
        q.index_file = Some(db.clone());
        for term in [
            "alpha AND beta",
            "report NEAR/1 Beta AND Alpha",
            "confidential",
        ] {
            q.rules[0].op = "expression".into();
            q.rules[0].value = term.into();
            assert!(collect(q.clone()).0.is_empty());
        }
        q.rules[0].value = "annual NEAR/1 report OR Zürich".into();
        let (rows, done) = collect(q.clone());
        assert_eq!(rows.len(), 1, "{done}");
        assert_eq!(rows[0]["name"], "team.zip");
        assert_eq!(rows[0]["match_count"], 3);
        assert_eq!(rows[0]["previews"].as_array().unwrap().len(), 1);
        assert_eq!(
            rows[0]["previews"][0]["location"],
            "design/summary.md · Line 1"
        );
        let file = serde_json::from_value(rows[0].clone()).unwrap();
        let cancel = AtomicBool::new(false);
        let first =
            serde_json::to_value(match_page(q.clone(), &file, 0, &cancel).unwrap()).unwrap();
        assert_eq!(first["previews"].as_array().unwrap().len(), 3);
        assert_eq!(first["previews"][0], rows[0]["previews"][0]);
        let last = serde_json::to_value(match_page(q.clone(), &file, 2, &cancel).unwrap()).unwrap();
        assert_eq!(last["match_count"], 3);
        assert_eq!(last["previews"][0], first["previews"][2]);
        assert_eq!(last["previews"][0]["location"], "notes/plan.json · Line 1");
        assert_eq!(last["previews"][0]["hit"], "Zürich");
        q.rules[0].op = "contains".into();
        q.rules[0].value = "report Beta".into();
        assert!(collect(q.clone()).0.is_empty());
        q.rules[0].value = "tax report".into();
        assert_eq!(
            collect(q.clone()).0[0]["previews"][0]["location"],
            "notes.txt · Line 1"
        );
    }
}

#[test]
fn result_subset_only_visits_current_visible_candidates_without_recursing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Folder");
    fs::create_dir_all(root.join("nested")).unwrap();
    for name in [
        "one.txt",
        "two.txt",
        ".hidden.txt",
        "nested/three.txt",
        "../other.txt",
    ] {
        fs::write(root.join(name), "Budget and tax").unwrap();
    }
    let mut q = make_query(&root, "budget NEAR/1 tax");
    q.within = Some(vec![]);
    assert!(collect(q.clone()).0.is_empty());
    q.within = Some(
        [
            "one.txt",
            "one.txt",
            "nested",
            ".hidden.txt",
            "../other.txt",
            "missing.txt",
        ]
        .map(|name| root.join(name).to_str().unwrap().to_owned())
        .into(),
    );
    let (rows, done) = collect(q.clone());
    assert_eq!(rows.len(), 1, "{done}");
    assert_eq!(rows[0]["name"], "one.txt");
    q.rules[0].value = "budget AND".into();
    assert!(validate(&q).is_err());
    q.rules[0].value = "budget".into();
    q.calculate_folder_sizes = true;
    assert!(validate(&q).is_err());
}

#[test]
fn archive_preview_budget_and_offsets_span_multiple_members() {
    let dir = tempfile::tempdir().unwrap();
    zip_file(
        &dir.path().join("reports.zip"),
        &[
            ("a.txt", "tax\ntax\ntax"),
            ("skip.txt", "tax\nexclude"),
            ("b.txt", "tax\ntax\ntax"),
            ("c.txt", "tax"),
        ],
    );
    let mut q = make_query(dir.path(), "tax");
    // The second rule rejects an entry after the first rule has found hits.
    q.rules.push(Rule {
        field: "content".into(),
        op: "not_contains".into(),
        value: "exclude".into(),
    });
    let row = collect(q.clone()).0.remove(0);
    assert_eq!(row["match_count"], 7);
    assert_eq!(row["previews"].as_array().unwrap().len(), 1);
    let file = serde_json::from_value(row).unwrap();
    let page = |offset| {
        let batch = match_page(q.clone(), &file, offset, &AtomicBool::new(false)).unwrap();
        serde_json::to_value(batch).unwrap()
    };
    let first = page(0);
    assert_eq!(first["previews"].as_array().unwrap().len(), 5);
    assert_eq!(first["previews"][4]["location"], "b.txt · Line 2");
    let last = page(5);
    assert_eq!(last["match_count"], 7);
    assert_eq!(last["previews"].as_array().unwrap().len(), 2);
    assert_eq!(last["previews"][0]["location"], "b.txt · Line 3");
    assert_eq!(last["previews"][1]["location"], "c.txt · Line 1");
}

#[test]
fn lazily_page_original_text_and_reject_changed_results() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("long.log");
    fs::write(&path, "bütçe\n".repeat(12)).unwrap();
    let mut q = make_query(root, "BUTCE");
    q.diacritics_sensitive = false;
    let cancel = AtomicBool::new(false);
    for op in ["expression", "contains", "regex"] {
        q.rules[0].op = op.into();
        let row = collect(q.clone()).0.remove(0);
        assert_eq!(row["previews"].as_array().unwrap().len(), 1);
        assert_eq!(row["match_count"], 12);
        let file = serde_json::from_value(row).unwrap();
        let first =
            serde_json::to_value(match_page(q.clone(), &file, 0, &cancel).unwrap()).unwrap();
        assert_eq!(first["previews"].as_array().unwrap().len(), 5);
        assert_eq!(first["previews"][4]["location"], "Line 5");
        let next = serde_json::to_value(match_page(q.clone(), &file, 5, &cancel).unwrap()).unwrap();
        assert_eq!(next["previews"][0]["location"], "Line 6");
        assert_eq!(next["previews"][0]["hit"], "bütçe");
        let last =
            serde_json::to_value(match_page(q.clone(), &file, 10, &cancel).unwrap()).unwrap();
        assert_eq!(last["previews"].as_array().unwrap().len(), 2);
        assert_eq!(last["match_count"], 12);
    }
    let file = entry(&path, &path.metadata().unwrap());
    fs::write(&path, "new data").unwrap();
    assert!(match_page(q, &file, 5, &cancel).is_err());
}

#[cfg(unix)]
#[test]
fn refinement_and_paging_reject_a_replaced_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Folder");
    let old = dir.path().join("moved");
    fs::create_dir(&root).unwrap();
    let path = root.join("report.txt");
    fs::write(&path, "Budget and tax").unwrap();
    let file = entry(&path, &path.metadata().unwrap());
    let mut q = make_query(&root, "budget");
    fs::rename(&root, &old).unwrap();
    std::os::unix::fs::symlink(&old, &root).unwrap();
    assert!(match_page(q.clone(), &file, 0, &AtomicBool::new(false)).is_err());
    q.within = Some(vec![file.path]);
    assert!(validate(&q).is_err());
}

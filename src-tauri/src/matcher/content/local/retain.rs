//! Apply a shared folder selection and exclusions atomically to both caches.
//! The caller has stopped the background worker and holds the foreground job gate.
use super::{
    policy::{Exclusions, Policy},
    scope::Scope,
    Index,
};
use std::path::Path;

impl Index {
    pub(crate) fn apply_cache_scope(path: &Path, policy: &Policy) -> Result<(), String> {
        // Resolve a disk before opening a transaction. An unplugged drive
        // must never be interpreted as a request to remove everything.
        let scope = policy
            .document_cache
            .as_ref()
            .ok_or("Choose a document cache mode.")?
            .compile()?;
        let exclusions = policy.exclusions()?;
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(());
        }
        let index = Index::connect_scoped(path, None, policy, scope)
            .ok_or("Cannot open the local index.")?;
        index
            .remove_outside_scope(&exclusions)
            .map_err(|e| format!("Could not change the document cache. {e}"))
    }

    fn remove_outside_scope(&self, exclusions: &Exclusions) -> rusqlite::Result<()> {
        let mut state = self.state.lock().unwrap();
        let tx = state
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // Changing an allowlist can replace a parent snapshot with one
        // specific child. Keep still-allowed text for the new snapshot.
        if let Scope::Folders(folders) = &self.scope {
            let mut roots =
                tx.prepare("SELECT root FROM scopes UNION SELECT root FROM pending_refresh")?;
            let paths = roots
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for root in paths {
                if !folders.contains(Path::new(&root)) {
                    tx.execute("DELETE FROM pending_refresh WHERE root=?", [&root])?;
                    tx.execute(
                        "DELETE FROM files WHERE scope=(SELECT id FROM scopes WHERE root=?)",
                        [&root],
                    )?;
                    tx.execute("DELETE FROM scopes WHERE root=?", [&root])?;
                }
            }
        }
        if exclusions.active() {
            prune_filenames(&tx, exclusions)?;
        }
        if !self.documents_enabled() {
            tx.execute_batch(
                "DELETE FROM documents;
                    DELETE FROM passages_v1;
                    INSERT INTO terms(terms) VALUES ('delete-all');",
            )?;
        } else {
            // Scan the small unique path index in bounded pages. Reading
            // document bodies here would cost several GiB on a full index.
            let retain =
                |path: &Path| self.allows_document(path) && !exclusions.excludes(path, false);
            let mut cursor = Vec::<u8>::new();
            let mut scan =
                tx.prepare("SELECT path,id FROM documents WHERE path>? ORDER BY path LIMIT 256")?;
            let mut remove = tx.prepare("DELETE FROM documents WHERE id=?")?;
            loop {
                let mut rows = scan.query([&cursor])?;
                let mut discard = Vec::new();
                let mut count = 0;
                while let Some(row) = rows.next()? {
                    cursor = row.get(0)?;
                    count += 1;
                    // All cached paths are stored as OS-encoded bytes.
                    #[cfg(unix)]
                    let keep = {
                        use std::os::unix::ffi::OsStrExt;
                        retain(Path::new(std::ffi::OsStr::from_bytes(&cursor)))
                    };
                    #[cfg(not(unix))]
                    let keep = std::str::from_utf8(&cursor).is_ok_and(|p| retain(Path::new(p)));
                    if !keep {
                        discard.push(row.get::<_, i64>(1)?);
                    }
                }
                drop(rows);
                // The database triggers also remove terms and passage vectors.
                for id in discard {
                    remove.execute([id])?;
                }
                if count < 256 {
                    break;
                }
            }
        }
        tx.commit()
    }
}

// Also clean paused, detached and temporarily unavailable snapshots. Refresh
// alone only visits online folders. Deletion triggers maintain filename FTS.
fn prune_filenames(
    tx: &rusqlite::Transaction<'_>,
    exclusions: &Exclusions,
) -> rusqlite::Result<()> {
    let mut read = tx.prepare("SELECT id,path,kind FROM files WHERE id>? ORDER BY id LIMIT 256")?;
    let mut remove = tx.prepare("DELETE FROM files WHERE id=?")?;
    let mut cursor = 0i64;
    loop {
        let mut rows = read.query([cursor])?;
        let mut discard = Vec::new();
        let mut count = 0;
        while let Some(row) = rows.next()? {
            cursor = row.get(0)?;
            count += 1;
            let path: String = row.get(1)?;
            if exclusions.excludes(Path::new(&path), row.get::<_, String>(2)? == "folder") {
                discard.push(cursor);
            }
        }
        drop(rows);
        for id in discard {
            remove.execute([id])?;
        }
        if count < 256 {
            break;
        }
    }
    tx.execute(
        "UPDATE scopes SET entries=(SELECT count(*) FROM files WHERE scope=scopes.id)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::content::{
        local::{policy::DocumentCache, stats, FILE, TEST_INDEX},
        maintenance::build_fixture,
    };
    use std::fs;

    #[test]
    fn narrowing_then_disabling_preserves_filenames_and_removes_terms_and_vectors() {
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(FILE);
        let root = dir.path().join("Work");
        let keep = root.join("Receipts");
        let nested = keep.join("2026");
        let other = root.join("Receipts2");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(nested.join("a.txt"), "included text").unwrap();
        // Cross at least one page of the bounded cleanup query.
        for n in 0..260 {
            fs::write(other.join(format!("{n}.txt")), "outside selection").unwrap();
        }
        let roots = [root];
        build_fixture(&db, &roots, Policy::default());
        assert!(stats(&db).2 > 260);
        assert_eq!(stats(&db).0, 261);
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute(
            "INSERT INTO passages_v1 SELECT id, zeroblob(10) FROM documents",
            [],
        )
        .unwrap();
        let count = |sql| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        let selected = Policy {
            document_cache: Some(DocumentCache::Folders {
                folders: vec![keep.to_string_lossy().into_owned()],
            }),
            ..Policy::default()
        };
        let off = Policy {
            document_cache: Some(DocumentCache::Off),
            ..Policy::default()
        };
        // Simulate an error late in the change. No partial deletion can leak out.
        conn.execute_batch("CREATE TRIGGER fail_cache BEFORE DELETE ON documents WHEN old.id=150 BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        assert!(Index::apply_cache_scope(&db, &off).is_err());
        assert_eq!(stats(&db).0, 261);
        assert_eq!(count("SELECT count(*) FROM passages_v1"), 261);
        conn.execute_batch("DROP TRIGGER fail_cache").unwrap();
        Index::apply_cache_scope(&db, &selected).unwrap();
        assert_eq!(count("SELECT count(*) FROM passages_v1"), 1);
        assert_eq!(
            count("SELECT count(*) FROM terms WHERE terms MATCH 'out'"),
            0
        );
        assert_eq!(
            count("SELECT count(*) FROM terms WHERE terms MATCH 'inc'"),
            1
        );
        assert_eq!(stats(&db).2, 0);
        let roots = [keep];
        // A background refresh must not refill the removed rows.
        build_fixture(&db, &roots, selected.clone());
        assert_eq!(stats(&db).0, 1);
        assert_eq!(stats(&db).2, 3);
        Index::apply_cache_scope(&db, &off).unwrap();
        build_fixture(&db, &roots, off);
        assert_eq!(stats(&db).0, 0);
        assert_eq!(stats(&db).2, 3);
        assert_eq!(count("SELECT count(*) FROM passages_v1"), 0);
        assert_eq!(
            count("SELECT count(*) FROM terms WHERE terms MATCH 'inc'"),
            0
        );
        assert_eq!(
            fs::read_to_string(nested.join("a.txt")).unwrap(),
            "included text"
        );
        build_fixture(&db, &roots, selected);
        assert_eq!(stats(&db).0, 1);
        assert_eq!(
            count("SELECT count(*) FROM terms WHERE terms MATCH 'inc'"),
            1
        );
    }

    #[test]
    fn exclusions_remove_both_old_and_incoming_entries_even_after_a_refresh() {
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(FILE);
        let root = dir.path().join("Work");
        let blocked = root.join("Receipts");
        let keep = root.join("Receipts2");
        fs::create_dir_all(blocked.join("sub")).unwrap();
        fs::create_dir(&keep).unwrap();
        fs::write(blocked.join("sub/private.txt"), "outside").unwrap();
        fs::write(keep.join("a.txt"), "keep").unwrap();
        fs::write(keep.join("thumbnail.png"), "image").unwrap();
        fs::write(keep.join("skip.csv"), "excluded").unwrap();
        let selected = Policy {
            document_cache: Some(DocumentCache::Folders {
                folders: vec![root.to_string_lossy().into_owned()],
            }),
            excluded_paths: vec![blocked.to_string_lossy().into_owned()],
            documents_only: true,
            exclude_system: true,
            patterns: "skip.*".into(),
            ..Policy::default()
        };
        let roots = [root];
        build_fixture(&db, &roots, Policy::default());
        assert_eq!(stats(&db).0, 3);
        Index::apply_cache_scope(&db, &selected).unwrap();
        assert_eq!(stats(&db).0, 1);
        assert_eq!(stats(&db).2, 3);
        fs::write(blocked.join("new.txt"), "never cache").unwrap();
        build_fixture(&db, &roots, selected);
        assert_eq!(stats(&db).0, 1);
        assert_eq!(stats(&db).2, 3);
        assert!(blocked.join("sub/private.txt").is_file());
    }

    #[test]
    fn unavailable_disk_and_invalid_selections_leave_the_old_cache_intact() {
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(FILE);
        let folder = dir.path().join("existing");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "words").unwrap();
        build_fixture(&db, std::slice::from_ref(&folder), Policy::default());
        for choice in [
            None,
            Some(DocumentCache::Folders {
                folders: vec!["../unsafe".into()],
            }),
            Some(DocumentCache::Disk {
                disk: folder.to_string_lossy().into_owned(),
            }),
        ] {
            assert!(Index::apply_cache_scope(
                &db,
                &Policy {
                    document_cache: choice,
                    ..Policy::default()
                }
            )
            .is_err());
            assert_eq!(stats(&db).0, 1);
        }
    }
}

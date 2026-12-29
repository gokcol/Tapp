//! Explicit maintenance. Keep the original row IDs and all searchable data.
//! Completed batches remain valid if the app quits or a later batch fails.
use super::{codec, ACTIVE, MAX_CACHED_TEXT};
use rusqlite::{params, types::ValueRef, Connection, OpenFlags, TransactionBehavior};
use std::{fs, path::Path, time::Duration};

const MIB: u64 = 1024 * 1024;

#[cfg(unix)]
fn available(dir: &Path) -> Option<u64> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::uninit();
    // statvfs initializes this output structure on success. f_bavail excludes
    // reserved blocks unavailable to the current user.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), info.as_mut_ptr()) != 0 {
            return None;
        }
        info.assume_init()
    };
    Some((info.f_bavail as u64).saturating_mul(info.f_frsize as u64))
}

#[cfg(windows)]
fn available(dir: &Path) -> Option<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // The directory is NUL-terminated and the optional totals are unused.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, null_mut(), null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(not(any(unix, windows)))]
fn available(_: &Path) -> Option<u64> {
    None
}

fn check_space(free: Option<u64>, size: u64) -> Result<(), String> {
    // Allow for VACUUM's temporary database and rollback journal, plus space
    // for replacing a large row in a database with no reusable pages yet.
    let required = size.saturating_mul(2).saturating_add(64 * MIB);
    if free.ok_or("Cannot check available disk space.")? < required {
        return Err(format!(
            "Compacting this index needs at least {} MiB of free disk space for temporary files.",
            required.div_ceil(MIB)
        ));
    }
    Ok(())
}

fn sql_error(error: rusqlite::Error) -> String {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked, DiskFull};
    match error.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => "The index is busy. Please try again.".into(),
        Some(DiskFull) => "Not enough disk space to finish compacting the index.".into(),
        _ => format!("Could not compact the index. {error}"),
    }
}

fn verified(bytes: &[u8], limit: usize) -> Result<Option<Vec<u8>>, String> {
    let Some(frame) = codec::pack(bytes) else {
        return Ok(None);
    };
    if codec::unpack(&frame, limit).as_deref() != Some(bytes) {
        return Err("Could not verify compressed data. The current batch was rolled back.".into());
    }
    Ok(Some(frame))
}

fn convert(db: &mut Connection) -> Result<bool, String> {
    // Bound the work even if another process appends documents between batches.
    let last: i64 = db
        .query_row("SELECT coalesce(max(id),0) FROM documents", [], |r| {
            r.get(0)
        })
        .map_err(sql_error)?;
    let mut cursor = 0i64;
    let mut changed = false;
    while cursor < last {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_error)?;
        let mut bytes = 0usize;
        for _ in 0..64 {
            // Finish each read before mutating the table. SQLite owns the
            // original bytes until verification completes, one row at a time.
            let mut read = tx
                .prepare_cached(
                    "SELECT id,body,locations FROM documents
                     WHERE id>? AND id<=? AND length(locations)<=?
                       AND (typeof(body)='text' OR length(locations)>=?)
                     ORDER BY id LIMIT 1",
                )
                .map_err(sql_error)?;
            let mut rows = read
                .query(params![
                    cursor,
                    last,
                    codec::MAX_LOCATION_BYTES as i64,
                    codec::MIN_BYTES as i64
                ])
                .map_err(sql_error)?;
            let Some(row) = rows.next().map_err(sql_error)? else {
                cursor = last;
                break;
            };
            cursor = row.get(0).map_err(sql_error)?;
            let text = match row.get_ref(1).map_err(sql_error)? {
                ValueRef::Text(text) if text.len() <= MAX_CACHED_TEXT => {
                    bytes += text.len();
                    verified(text, MAX_CACHED_TEXT)?
                }
                _ => None,
            };
            let locations = match row.get_ref(2).map_err(sql_error)? {
                ValueRef::Blob(json) if json.starts_with(b"{") => {
                    bytes += json.len();
                    verified(json, codec::MAX_LOCATION_BYTES)?
                }
                _ => None,
            };
            drop(rows);
            if text.is_some() || locations.is_some() {
                // An UPDATE leaves document IDs, stamps, FTS and passage rows
                // untouched. Dropping the transaction rolls back on any error.
                tx.prepare_cached(
                    "UPDATE documents SET body=coalesce(?,body),locations=coalesce(?,locations)
                     WHERE id=?",
                )
                .map_err(sql_error)?
                .execute(params![text, locations, cursor])
                .map_err(sql_error)?;
                changed = true;
            }
            if cursor == last || bytes >= MIB as usize {
                break;
            }
        }
        tx.commit().map_err(sql_error)?;
    }
    Ok(changed)
}

pub(crate) fn compact(path: &Path) -> Result<u64, String> {
    let _guard = ACTIVE
        .try_write()
        .map_err(|_| "Wait for the current search to finish.")?;
    let meta = path
        .symlink_metadata()
        .map_err(|_| "No local index is available.")?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("No local index is available.".into());
    }
    // Resolve aliases such as macOS /var without following the file itself.
    let dir = path.parent().ok_or("Cannot locate the index folder.")?;
    #[cfg(unix)]
    let dir = dir
        .canonicalize()
        .map_err(|_| "Cannot locate the index folder.")?;
    let file = dir.join(path.file_name().ok_or("Cannot locate the index.")?);
    let mut db = Connection::open_with_flags(
        &file,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(sql_error)?;
    db.busy_timeout(Duration::from_millis(250))
        .map_err(sql_error)?;
    db.execute_batch(
        "PRAGMA cache_size=-2048; PRAGMA temp_store=FILE;
         PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;",
    )
    .map_err(sql_error)?;
    check_space(available(dir.as_ref()), meta.len())?;
    let changed = convert(&mut db)?;
    let free: i64 = db
        .pragma_query_value(None, "freelist_count", |r| r.get(0))
        .map_err(sql_error)?;
    if changed || free > 0 {
        db.flush_prepared_statement_cache();
        // SQLite's own atomic VACUUM preserves the original database on
        // failure. Freed pages from prior batches are still reusable.
        db.execute_batch("VACUUM").map_err(sql_error)?;
    }
    drop(db);
    let after = fs::metadata(&file).map_err(|e| e.to_string())?.len();
    Ok(meta.len().saturating_sub(after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::content::local::{Document, Index, Lookup, FILE, TEST_INDEX};

    #[test]
    fn protects_missing_busy_and_linked_indexes_and_checks_scratch_space() {
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        assert!(compact(&path).is_err());
        assert!(!path.exists());
        let index = Index::connect(&path, None, &Default::default()).unwrap();
        assert!(compact(&path).unwrap_err().contains("current search"));
        drop(index);
        #[cfg(unix)]
        {
            let link = dir.path().join("alias");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(compact(&link).is_err());
        }
        assert!(check_space(None, MIB).is_err());
        assert!(check_space(Some(65 * MIB), MIB).is_err());
        assert!(check_space(Some(66 * MIB), MIB).is_ok());
        assert_eq!(compact(&path).unwrap(), 0);
    }

    #[test]
    fn compaction_preserves_exact_text_locations_search_and_vectors() {
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db_file = dir.path().join(FILE);
        let paths = ["legacy", "mixed", "packed"].map(|p| dir.path().join(p));
        let mut doc = Document::empty();
        for _ in 0..4096 {
            doc.locations.page_starts.push(doc.text.len());
            doc.text.push_str("Report İß 🌍 déjà vu\n");
        }
        let json = serde_json::to_vec(&doc.locations).unwrap();
        let index = Index::connect(&db_file, None, &Default::default()).unwrap();
        for path in &paths {
            index.store(path, "stamp", &doc);
            index.save_passages(path, "stamp", b"saved passage");
        }
        index.finish();
        drop(index);
        {
            let db = Connection::open(&db_file).unwrap();
            db.execute("UPDATE documents SET body=? WHERE id=1", [&doc.text])
                .unwrap();
            db.execute(
                "UPDATE documents SET locations=? WHERE id IN (1,2)",
                [&json],
            )
            .unwrap();
        }
        let before = db_file.metadata().unwrap().len();
        let saved = compact(&db_file).unwrap();
        assert!(saved > 0);
        assert_eq!(saved + db_file.metadata().unwrap().len(), before);
        assert_eq!(compact(&db_file).unwrap(), 0);
        let index = Index::connect(&db_file, Some("rep".into()), &Default::default()).unwrap();
        for path in paths {
            let Lookup::Found(found) = index.lookup(&path, "stamp") else {
                panic!("lost FTS hit");
            };
            assert_eq!(found.text, doc.text);
            assert_eq!(serde_json::to_vec(&found.locations).unwrap(), json);
            assert_eq!(index.passages(&path, "stamp").unwrap(), b"saved passage");
        }
    }

    #[test]
    fn a_failed_write_rolls_back_the_batch_and_keeps_previous_batches_readable() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE documents(id INTEGER PRIMARY KEY, body TEXT, locations BLOB);
             CREATE TRIGGER interrupt BEFORE UPDATE ON documents WHEN old.id=66 BEGIN
                 SELECT RAISE(ABORT, 'interrupted');
             END;",
        )
        .unwrap();
        let text = "unchanged ".repeat(256);
        for id in 1..=66 {
            db.execute(
                "INSERT INTO documents VALUES(?,?,?)",
                params![id, text, b"{}"],
            )
            .unwrap();
        }
        assert!(convert(&mut db).is_err());
        assert!(db.is_autocommit());
        for id in 1..=66 {
            let row = db
                .query_row("SELECT body FROM documents WHERE id=?", [id], |r| {
                    if id <= 64 {
                        let frame: Vec<u8> = r.get(0)?;
                        Ok(codec::unpack(&frame, MAX_CACHED_TEXT).unwrap())
                    } else {
                        Ok(r.get::<_, String>(0)?.into_bytes())
                    }
                })
                .unwrap();
            assert_eq!(row, text.as_bytes());
        }
    }
}

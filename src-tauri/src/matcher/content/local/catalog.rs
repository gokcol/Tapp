//! Persistent, per-root snapshots. Contents and names share a single SQLite
//! budget and clear guard. Publish names before starting any text writes.
use super::{normalized, Index};
use crate::search::{kind, millis, Query};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension, Result};
use std::{
    fs::Metadata,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS scopes(
 id INTEGER PRIMARY KEY, root TEXT UNIQUE NOT NULL, generation INTEGER NOT NULL, ready INTEGER NOT NULL, entries INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS pending_refresh(root TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS files(
 id INTEGER PRIMARY KEY, scope INTEGER, path TEXT, depth INTEGER, ext TEXT, kind TEXT,
 size INTEGER, modified INTEGER, created INTEGER, accessed INTEGER, generation INTEGER, UNIQUE(scope,path));
CREATE INDEX IF NOT EXISTS by_extension ON files(scope,ext);
CREATE INDEX IF NOT EXISTS by_kind ON files(scope,kind);
CREATE INDEX IF NOT EXISTS by_modified ON files(scope,modified);
CREATE INDEX IF NOT EXISTS by_size ON files(scope,size);
CREATE VIRTUAL TABLE IF NOT EXISTS filenames USING fts5(
 name, tokenize='trigram case_sensitive 1', content='', contentless_delete=1, detail=none);
CREATE TRIGGER IF NOT EXISTS forget_filename AFTER DELETE ON files BEGIN
 DELETE FROM filenames WHERE rowid=old.id;
END;";

#[derive(Clone, Copy)]
pub(crate) struct Scope {
    id: i64,
    generation: i64,
}

impl Index {
    pub(crate) fn begin_root(&self, root: &Path) -> Result<Scope> {
        self.state.lock().unwrap().db.query_row(
            "INSERT INTO scopes(root,generation,ready) VALUES (?,1,0)
             ON CONFLICT(root) DO UPDATE SET generation=generation+1,ready=0 RETURNING id,generation",
            [root.to_string_lossy()],|r| Ok(Scope{id:r.get(0)?,generation:r.get(1)?}))
    }

    // Mark only full refreshes. An interrupted document pass leaves a valid
    // filename snapshot, so the ready flag alone cannot detect interruption.
    pub(crate) fn refresh_pending(&self, roots: &[PathBuf], pending: bool) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        // A failed metadata batch may still own a write transaction. Keep
        // earlier commits, but never publish the incomplete batch.
        if !pending && !s.db.is_autocommit() {
            s.db.execute_batch("ROLLBACK")?;
            s.pending = 0;
            s.pending_bytes = 0;
        }
        let tx = s.db.transaction()?;
        let sql = if pending {
            "INSERT OR IGNORE INTO pending_refresh(root) VALUES (?)"
        } else {
            "DELETE FROM pending_refresh WHERE root=?"
        };
        for root in roots {
            tx.execute(sql, [root.to_string_lossy()])?;
        }
        tx.commit()
    }

    // Only a targeted subtree needs the new generation. Keep the rest of
    // the root searchable and leave its records untouched.
    pub(crate) fn begin_changes(&self, root: &Path) -> Result<Option<Scope>> {
        self.state
            .lock()
            .unwrap()
            .db
            .query_row(
                "UPDATE scopes SET generation=generation+1 WHERE root=? AND ready=1 RETURNING id,generation",
                [root.to_string_lossy()],
                |r| {
                    Ok(Scope {
                        id: r.get(0)?,
                        generation: r.get(1)?,
                    })
                },
            )
            .optional()
    }

    // Range scans use the existing (scope,path) index. A separator boundary
    // distinguishes Work from Work2, with no special treatment for % or _.
    pub(crate) fn subtree_page(
        &self,
        scope: Scope,
        dir: &Path,
        after: &str,
    ) -> Result<Vec<(String, bool, bool)>> {
        let dir = dir.to_string_lossy();
        let sep = std::path::MAIN_SEPARATOR;
        let lower = format!("{dir}{sep}");
        let upper = format!("{dir}{}", (sep as u8 + 1) as char);
        let s = self.state.lock().unwrap();
        let mut stmt = s.db.prepare_cached(
            "SELECT path,generation=?,kind='file' FROM files WHERE scope=? AND path>? AND path<? ORDER BY path LIMIT 256",
        )?;
        let rows = stmt.query_map(
            params![scope.generation, scope.id, after.max(&lower), upper],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        rows.collect()
    }

    pub(crate) fn record(
        &self,
        scope: Scope,
        path: &Path,
        depth: usize,
        meta: &Metadata,
    ) -> Result<()> {
        let Some(text) = path.to_str() else {
            return Ok(());
        };
        let mut s = self.state.lock().unwrap();
        if s.pending == 0 {
            s.db.execute_batch("BEGIN IMMEDIATE")?;
        }
        let db = &s.db;
        let size = meta.len().min(i64::MAX as u64) as i64;
        let depth = depth as i64;
        let modified = meta.modified().map(millis).unwrap_or(0) as i64;
        let created = meta.created().ok().map(|t| millis(t) as i64);
        let accessed = meta.accessed().ok().map(|t| millis(t) as i64);
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let added=normalized().with_text(ext,false,|ext|db.prepare_cached(
            "INSERT INTO files(scope,path,depth,ext,kind,size,modified,created,accessed,generation)
             VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(scope,path) DO NOTHING")?.execute(
                 params![scope.id,text,depth,ext,kind(meta),size,modified,created,accessed,scope.generation]))?;
        if added > 0 {
            let id = db.last_insert_rowid();
            db.prepare_cached("UPDATE scopes SET entries=entries+1 WHERE id=? AND ready=1")?
                .execute([scope.id])?;
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or(text);
            normalized().with_text(name, false, |name| {
                db.prepare_cached("INSERT INTO filenames(rowid,name) VALUES(?,?)")?
                    .execute(params![id, name])
            })?;
        } else {
            db.prepare_cached("UPDATE files SET depth=?,kind=?,size=?,modified=?,created=?,accessed=?,generation=? WHERE scope=? AND path=?")?
                .execute(params![depth,kind(meta),size,modified,created,accessed,scope.generation,scope.id,text])?;
        }
        s.pending += 1;
        if s.pending >= 512 {
            s.commit()?;
        }
        Ok(())
    }

    pub(crate) fn remove_record(&self, scope: Scope, path: &Path) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        if s.pending == 0 {
            s.db.execute_batch("BEGIN IMMEDIATE")?;
        }
        if s.db.execute(
            "DELETE FROM files WHERE scope=? AND path=?",
            params![scope.id, path.to_string_lossy()],
        )? > 0
        {
            s.db.execute(
                "UPDATE scopes SET entries=entries-1 WHERE id=? AND ready=1",
                [scope.id],
            )?;
        }
        s.pending += 1;
        if s.pending >= 256 {
            s.commit()?;
        }
        Ok(())
    }

    // Commit in chunks. A stopped or interrupted build must never be marked ready.
    pub(crate) fn complete_root(&self, scope: Scope, stop: &AtomicBool) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        s.commit()?;
        while !stop.load(Ordering::Relaxed) && self.writable() {
            let n=s.db.execute("DELETE FROM files WHERE id IN (SELECT id FROM files WHERE scope=? AND generation<>? LIMIT 1024)",
                               params![scope.id,scope.generation])?;
            if n == 0 {
                s.db.execute("UPDATE scopes SET ready=1,entries=(SELECT count(*) FROM files WHERE scope=?1) WHERE id=?1 AND generation=?2",
                    params![scope.id,scope.generation])?;
                break;
            }
        }
        Ok(())
    }

    // The extension index includes SQLite row IDs in ascending order. This
    // skips unrelated paths even in folders containing millions of binaries.
    pub(crate) fn document_page(
        &self,
        scope: Scope,
        ext: &str,
        after: i64,
    ) -> Result<Vec<(i64, String)>> {
        let s = self.state.lock().unwrap();
        let mut stmt = s.db.prepare_cached(
            "SELECT id,path FROM files INDEXED BY by_extension
             WHERE scope=? AND ext=? AND id>? AND kind='file' ORDER BY id LIMIT 256",
        )?;
        let rows = stmt.query_map(params![scope.id, ext, after], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        rows.collect()
    }

    pub(crate) fn forget_root(&self, root: &Path) -> Result<()> {
        let s = self.state.lock().unwrap();
        let root = root.to_string_lossy();
        s.db.execute("DELETE FROM pending_refresh WHERE root=?", [&root])?;
        s.db.execute("UPDATE scopes SET ready=0 WHERE root=?", [&root])?;
        while s.db.execute("DELETE FROM files WHERE id IN (SELECT id FROM files WHERE scope=(SELECT id FROM scopes WHERE root=?) LIMIT 1024)",[&root])?>0 {}
        s.db.execute("DELETE FROM scopes WHERE root=?", [&root])?;
        Ok(())
    }
}

// Push down necessary conditions only. All candidates pass the regular
// matcher and live metadata checks before they can reach a result batch.
fn filename_grams(text: &str, fragments: bool) -> Option<String> {
    // Include digits and punctuation across token boundaries. FTS5 detail=none
    // accepts single trigrams, so intersect a bounded number and verify in Rust.
    normalized().with_text(text, false, |s| {
        let mut grams = Vec::new();
        // A fragment can occur anywhere in a name. Never cross a fragment
        // boundary, even when the user separated terms with a single space.
        let mut add = |literal: &str, limit| {
            let chars: Vec<char> = literal.chars().take(96).collect();
            if chars.len() >= 3 && !chars.contains(&'\0') {
                for w in chars.windows(3).step_by((chars.len() - 2).div_ceil(limit)) {
                    let gram = format!("\"{}\"", w.iter().collect::<String>().replace('"', "\"\""));
                    if !grams.contains(&gram) {
                        grams.push(gram);
                    }
                }
            }
        };
        if fragments {
            let longest = s.split_whitespace().max_by_key(|s| s.len())?;
            add(longest, 16);
            for term in s
                .split_whitespace()
                .filter(|t| *t != longest && t.len() >= 3)
                .take(2)
            {
                add(term, 3);
            }
        } else {
            add(s, 16);
        }
        (!grams.is_empty()).then(|| grams.join(" AND "))
    })
}

struct Plan {
    from: &'static str,
    cursor: &'static str,
    filters: String,
    args: Vec<Value>,
    ordered_equality: bool,
}
impl Plan {
    fn new(q: &Query) -> Self {
        let mut plan = Self {
            from: "files f",
            cursor: "f.id",
            filters: String::new(),
            args: vec![],
            ordered_equality: false,
        };
        if q.any && q.rules.len() > 1 {
            return plan;
        }
        let standard = !q.case_sensitive && q.diacritics_sensitive && q.language != "tr";
        if q.related.is_some() || q.rules.iter().any(|r| r.field == "content") {
            if let Some(grams) = super::required(q) {
                plan.from="terms CROSS JOIN documents d ON d.id=terms.rowid CROSS JOIN files f ON f.path=CAST(d.path AS TEXT)";
                plan.cursor = "terms.rowid";
                plan.filters.push_str(" AND terms MATCH ?");
                plan.args.push(grams.into());
            } else {
                // Semantic, short and case-sensitive queries still need text.
                // Skip files without a document instead of statting every path.
                plan.from = "documents d CROSS JOIN files f ON f.path=CAST(d.path AS TEXT)";
                plan.cursor = "d.id";
            }
        }
        for r in &q.rules {
            match r.field.as_str() {
                "name"
                    if standard
                        && plan.cursor == "f.id"
                        && matches!(
                            r.op.as_str(),
                            "contains" | "contains_all" | "words" | "starts" | "ends" | "equals"
                        ) =>
                {
                    if let Some(grams) =
                        filename_grams(&r.value, matches!(r.op.as_str(), "contains_all" | "words"))
                    {
                        plan.from = "filenames CROSS JOIN files f ON f.id=filenames.rowid";
                        plan.cursor = "filenames.rowid";
                        plan.filters.push_str(" AND filenames MATCH ?");
                        plan.args.push(grams.into());
                    }
                }
                "extension" if standard && r.op == "equals_any" => {
                    // Match the ordinary list parser. Bound the parameter count
                    // and leave larger lists to the final matcher.
                    normalized().with_text(&r.value, false, |s| {
                        let terms: Vec<_> = s
                            .split(',')
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                            .take(33)
                            .collect();
                        if (1..=32).contains(&terms.len()) {
                            plan.filters.push_str(" AND f.ext IN (");
                            plan.filters.push_str(&vec!["?"; terms.len()].join(","));
                            plan.filters.push(')');
                            plan.args
                                .extend(terms.into_iter().map(|term| Value::Text(term.to_owned())));
                        }
                    });
                }
                "extension" | "kind" if standard && r.op == "equals" => {
                    plan.ordered_equality = true;
                    plan.filters.push_str(if r.field == "kind" {
                        " AND f.kind=?"
                    } else {
                        " AND f.ext=?"
                    });
                    plan.args.push(
                        normalized()
                            .with_text(&r.value, false, str::to_owned)
                            .into(),
                    );
                }
                "size" | "modified" | "created" | "accessed" => {
                    let field = match r.field.as_str() {
                        "size" => "size",
                        "modified" => "modified",
                        "created" => "created",
                        _ => "accessed",
                    };
                    match r.op.as_str() {
                        "within" => {
                            if let Some((a, b)) = r.value.split_once(',') {
                                if let (Ok(a), Ok(b)) =
                                    (a.trim().parse::<i64>(), b.trim().parse::<i64>())
                                {
                                    plan.filters
                                        .push_str(&format!(" AND f.{field} BETWEEN ? AND ?"));
                                    plan.args.extend([Value::Integer(a), Value::Integer(b)]);
                                }
                            }
                        }
                        "equals" | "greater" | "less" | "before" | "after" => {
                            if let Ok(v) = r.value.trim().parse::<f64>() {
                                plan.ordered_equality |=
                                    r.op == "equals" && matches!(field, "size" | "modified");
                                let op = match r.op.as_str() {
                                    "greater" | "after" => ">",
                                    "less" | "before" => "<",
                                    _ => "=",
                                };
                                plan.filters.push_str(&format!(" AND f.{field}{op}?"));
                                plan.args.push(v.into());
                            }
                        }
                        _ => (),
                    }
                }
                _ => (),
            }
        }
        plan
    }

    // For a nested query, page the (scope,path) index instead of repeatedly
    // scanning its entire parent. Selective trigram searches retain FTS order.
    fn subtree(&mut self, root: &Path) -> Value {
        let dir = root.to_string_lossy().into_owned();
        let sep = std::path::MAIN_SEPARATOR;
        let lower = format!("{dir}{sep}");
        let upper = format!("{dir}{}", (sep as u8 + 1) as char);
        let start = if matches!(self.cursor, "f.id" | "d.id") {
            if self.cursor == "d.id" {
                self.from = "files f CROSS JOIN documents d ON d.path=CAST(f.path AS BLOB)";
            }
            self.cursor = "f.path";
            Value::Text(dir.clone())
        } else {
            self.filters.push_str(" AND f.path>=?");
            self.args.push(dir.clone().into());
            Value::Integer(0)
        };
        // Include the requested directory itself, as in an exact-root search.
        // The separator range excludes siblings like Work!, Work2 and Work.old.
        self.filters
            .push_str(" AND f.path<? AND (f.path=? OR f.path>?)");
        self.args.extend([upper.into(), dir.into(), lower.into()]);
        start
    }

    fn sql(&self, from: &str, first: bool) -> String {
        let key = self.cursor;
        let column = if key == "f.path" { "f.id" } else { key };
        let op = if first && key == "f.path" { ">=" } else { ">" };
        format!("SELECT {column}, f.path FROM {from} WHERE f.scope=? AND f.depth<=? AND {key}{op}? {filters} ORDER BY {key} LIMIT 256",
            filters=self.filters)
    }
}

struct Snapshot {
    id: i64,
    root: PathBuf,
    depth: i64,
}

// Resolve every root before emitting results. A ready ancestor alone is not
// sufficient: an excluded folder, a newly created directory or a path through
// a replaced symlink must not be presented as covered by that snapshot.
fn snapshots(db: &Connection, q: &Query) -> Result<Option<Vec<Snapshot>>> {
    let mut exact = db.prepare("SELECT id FROM scopes WHERE root=? AND ready=1")?;
    let mut resolved = Vec::with_capacity(q.roots.len());
    let mut ancestors = Vec::new();
    let mut exclusions = None;
    for name in &q.roots {
        let requested = Path::new(name);
        if !requested.is_absolute()
            || requested
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Ok(None);
        }
        if let Some(id) = exact.query_row([name], |r| r.get(0)).optional()? {
            resolved.push(Snapshot {
                id,
                root: requested.to_owned(),
                depth: 0,
            });
            continue;
        }
        if ancestors.is_empty() {
            let mut roots = db.prepare("SELECT id,root FROM scopes WHERE ready=1")?;
            let rows = roots.query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, PathBuf::from(r.get::<_, String>(1)?)))
            })?;
            ancestors = rows.collect::<Result<Vec<_>>>()?;
        }
        let Some((id, ancestor, relative)) = ancestors
            .iter()
            .filter_map(|(id, parent)| Some((*id, parent, requested.strip_prefix(parent).ok()?)))
            .max_by_key(|(_, parent, _)| parent.components().count())
        else {
            return Ok(None);
        };
        let mut root = ancestor.clone();
        let mut depth = 0;
        for part in relative.components() {
            let std::path::Component::Normal(name) = part else {
                return Ok(None);
            };
            root.push(name);
            depth += 1;
        }
        if depth > 0 {
            if q.policy.exclude_system
                || !q.policy.excluded_paths.is_empty()
                || !q.policy.folders.is_empty()
            {
                let filters = exclusions.get_or_insert_with(|| q.policy.exclusions());
                if !filters.as_ref().is_ok_and(|e| !e.excludes(&root, true)) {
                    return Ok(None);
                }
            }
            let mut folder = db.prepare_cached(
                "SELECT 1 FROM files WHERE scope=? AND path=? AND depth=? AND kind='folder'",
            )?;
            if !folder.exists(params![id, root.to_string_lossy(), depth])?
                || !crate::matcher::content::maintenance::visible_entry(ancestor, &root)
                    .is_some_and(|m| m.is_dir())
            {
                return Ok(None);
            }
        }
        resolved.push(Snapshot { id, root, depth });
    }
    Ok(Some(resolved))
}

// Fail the whole query before emitting any partial results for mixed scopes.
pub(crate) fn check_ready(q: &Query, cancel: &AtomicBool) -> std::result::Result<(), String> {
    let missing = if q.live_preview {
        "Local preview needs a ready index. Press Enter for a full search."
    } else {
        "Local index not ready. Refresh the selected folders in Index & OCR or choose Hybrid."
    };
    let path = q
        .index_file
        .as_ref()
        .ok_or("Cannot locate the local index. Choose Hybrid.")?;
    // Let SQLite open the snapshot directly. A separate file-existence
    // probe may disagree with a packaged Windows app's redirected file.
    let check = || -> Result<bool> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_millis(25))?;
        Ok(snapshots(&db, q)?.is_some())
    };
    wait_for_snapshot(check, path, cancel, missing)
}

// Retry a short writer lock, sharing violation or a snapshot that has just
// started publishing. Never create a database or fall back to a disk scan.
fn wait_for_snapshot(
    mut check: impl FnMut() -> Result<bool>,
    path: &Path,
    cancel: &AtomicBool,
    missing: &str,
) -> std::result::Result<(), String> {
    use rusqlite::ErrorCode::{CannotOpen, DatabaseBusy, DatabaseLocked, SystemIoFailure};
    for delay in [10, 20, 0] {
        if cancel.load(Ordering::Relaxed) {
            return Err("Search cancelled.".into());
        }
        match check() {
            Ok(true) => return Ok(()),
            Ok(false) if delay == 0 => return Err(missing.into()),
            Ok(false) => (),
            Err(e)
                if matches!(
                    e.sqlite_error_code(),
                    Some(DatabaseBusy | DatabaseLocked | CannotOpen | SystemIoFailure)
                ) =>
            {
                if delay == 0 {
                    if e.sqlite_error_code() == Some(CannotOpen)
                        && path
                            .symlink_metadata()
                            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                    {
                        return Err(missing.into());
                    }
                    return Err("Local index temporarily unavailable. Try the search again.".into());
                }
            }
            Err(e) => return Err(format!("Cannot read the local index. {e}")),
        }
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
    unreachable!()
}

#[test]
fn a_publishing_snapshot_gets_a_bounded_retry_before_reporting_missing() {
    let cancel = AtomicBool::new(false);
    let mut attempts = 0;
    let mut probe = || {
        attempts += 1;
        Ok(attempts == 2)
    };
    let path = Path::new("unused");
    assert!(wait_for_snapshot(&mut probe, path, &cancel, "missing").is_ok());
    assert_eq!(attempts, 2);
    let stopped = wait_for_snapshot(
        || {
            cancel.store(true, Ordering::Relaxed);
            Ok(false)
        },
        path,
        &cancel,
        "missing",
    );
    assert_eq!(stopped.unwrap_err(), "Search cancelled.");
}

// SQLite does not invoke the progress handler during a lock wait. Keep the
// existing 150 ms budget but let cancellation interrupt between short waits.
fn retry_busy<T>(cancel: &AtomicBool, mut read: impl FnMut() -> Result<T>) -> Result<T> {
    for _ in 0..9 {
        match read() {
            Err(e)
                if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
                    && !cancel.load(Ordering::Relaxed) =>
            {
                continue
            }
            result => return result,
        }
    }
    read()
}

#[test]
fn busy_retries_stop_on_cancellation_and_other_errors() {
    let cancel = AtomicBool::new(false);
    let mut attempts = 0;
    let busy = || {
        rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None)
    };
    let result: Result<()> = retry_busy(&cancel, || {
        attempts += 1;
        if attempts == 2 {
            cancel.store(true, Ordering::Relaxed);
        }
        Err(busy())
    });
    assert!(result.is_err());
    assert_eq!(attempts, 2);
    cancel.store(false, Ordering::Relaxed);
    let result: Result<()> = retry_busy(&cancel, || {
        attempts += 1;
        Err(rusqlite::Error::InvalidQuery)
    });
    assert!(result.is_err());
    assert_eq!(attempts, 3);
}

#[test]
fn metadata_pages_keep_scope_filters_order_and_early_stop() {
    let _guard = super::TEST_INDEX.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join(super::FILE);
    let mut q: Query = serde_json::from_value(serde_json::json!({
        "roots":[dir.path()], "local_index":true, "mode":"local", "any":false,
        "hidden":false, "packages":false, "case_sensitive":false, "max_depth":1,
        "rules":[{"field":"size","op":"greater","value":"32"}]
    }))
    .unwrap();
    q.index_file = Some(db.clone());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    conn.execute(
        "INSERT INTO scopes(id,root,generation,ready) VALUES(1,?,1,1)",
        [&q.roots[0]],
    )
    .unwrap();
    let prefix = dir.path().join("item-").to_string_lossy().into_owned();
    conn.execute(
        "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000)
         INSERT INTO files(id,scope,path,depth,size,generation)
         SELECT x,1+(x%7=0),? || x,1+(x%5=0),x%100,1 FROM n",
        [&prefix],
    )
    .unwrap();
    let expected: Vec<_> = (1..=1000)
        .filter(|x| x % 7 != 0 && x % 5 != 0 && x % 100 > 32)
        .map(|x| PathBuf::from(format!("{prefix}{x}")))
        .collect();
    assert!(expected.len() > 257);
    for limit in [257, expected.len()] {
        let mut paths = vec![];
        read(&q, &Arc::new(AtomicBool::new(false)), |_, p| {
            paths.push(p.to_owned());
            paths.len() < limit
        })
        .unwrap();
        assert_eq!(paths, expected[..limit]);
    }
}

pub(crate) fn read(
    q: &Query,
    cancel: &Arc<AtomicBool>,
    mut visit: impl FnMut(&Path, &Path) -> bool,
) -> Result<(), String> {
    // A Local content-only query has no candidates outside cache coverage.
    // Mixed name/content searches still use the complete filename catalog.
    let requires_content = q.related.is_some()
        || if q.any {
            !q.rules.is_empty() && q.rules.iter().all(|r| r.field == "content")
        } else {
            q.rules.iter().any(|r| r.field == "content")
        };
    let coverage = requires_content.then(|| q.policy.document_scope());
    let db = q.index_file.as_ref().ok_or("Local index unavailable.")?;
    let _guard = super::ACTIVE
        .try_read()
        .map_err(|_| "Index is being cleared.")?;
    let missing = "Build the selected folders in Index & OCR first, or choose Hybrid.";
    let mut read = || -> Result<bool> {
        let mut conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_millis(15))?;
        retry_busy(cancel, || {
            conn.execute_batch(&format!(
                "PRAGMA cache_size=-{}; PRAGMA temp_store=FILE",
                q.policy.cache_mib * 1024
            ))
        })?;
        let stop = cancel.clone();
        conn.progress_handler(2000, Some(move || stop.load(Ordering::Relaxed)))?;
        let Some(roots) = retry_busy(cancel, || snapshots(&conn, q))? else {
            return Ok(false);
        };
        for snapshot in roots {
            let root = snapshot.root.as_path();
            if coverage
                .as_ref()
                .is_some_and(|scope| !scope.intersects_root(root))
            {
                continue;
            }
            let mut plan = Plan::new(q);
            let start = if snapshot.depth == 0 {
                Value::Integer(0)
            } else {
                plan.subtree(root)
            };
            let mut fixed = [
                Value::Integer(snapshot.id),
                Value::Integer(q.max_depth as i64 + snapshot.depth),
                start,
            ];
            let sql = plan.sql(plan.from, true);
            let mut first = retry_busy(cancel, || conn.prepare_cached(&sql))?;
            // After the first page, seek strictly after the last path or
            // rowid. Avoid re-sorting broad metadata ranges on every page.
            let next_sql = if plan.cursor == "f.path" {
                Some(plan.sql(plan.from, false))
            } else if plan.cursor == "f.id" && !plan.ordered_equality {
                Some(plan.sql("files f NOT INDEXED", false))
            } else {
                None
            };
            let mut next = next_sql
                .as_ref()
                .map(|sql| retry_busy(cancel, || conn.prepare_cached(sql)))
                .transpose()?;
            let mut initial = true;
            while !cancel.load(Ordering::Relaxed) {
                // Release the read lock before visiting files or storing vectors.
                let stmt = if initial {
                    &mut first
                } else {
                    next.as_mut().unwrap_or(&mut first)
                };
                let page = retry_busy(cancel, || {
                    stmt.query_map(params_from_iter(fixed.iter().chain(&plan.args)), |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                    })?
                    .collect::<Result<Vec<_>>>()
                })?;
                let end = page.len() < 256;
                if !end {
                    let (id, path) = &page[255];
                    fixed[2] = if plan.cursor == "f.path" {
                        Value::Text(path.clone())
                    } else {
                        Value::Integer(*id)
                    };
                    initial = false;
                }
                for (_, path) in page {
                    let path = Path::new(&path);
                    if cancel.load(Ordering::Relaxed)
                        || (path.starts_with(root)
                            && coverage
                                .as_ref()
                                .is_none_or(|scope| scope.allows_document(path))
                            && !visit(root, path))
                    {
                        return Ok(true);
                    }
                }
                if end {
                    break;
                }
            }
        }
        Ok(true)
    };
    match read() {
        Ok(true) => Ok(()),
        Ok(false) => Err(missing.into()),
        Err(_) if cancel.load(Ordering::Relaxed) => Ok(()),
        Err(_) => Err("Local index unavailable. Refresh the folder or choose Hybrid.".into()),
    }
}

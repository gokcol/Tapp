//! Opt-in local content index. The walk remains authoritative for visibility,
//! file identity, access rights and rule evaluation.
#[cfg(test)]
mod benchmark;
pub(crate) mod catalog;
pub(crate) mod codec;
pub(crate) mod compact;
pub(crate) mod policy;
mod retain;
pub(crate) mod scope;
use super::{Document, Fold};
use crate::search::Query;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::{
    fs::Metadata,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex, RwLock, RwLockReadGuard,
    },
    time::{Duration, UNIX_EPOCH},
};

// Tests using independent databases still share the app-wide clear guard.
#[cfg(test)]
pub(crate) static TEST_INDEX: Mutex<()> = Mutex::new(());
static ACTIVE: RwLock<()> = RwLock::new(());
pub(crate) const FILE: &str = "content-v1.sqlite3";
pub(super) const MAX_CACHED_TEXT: usize = 4 * 1024 * 1024;

pub(crate) fn clear(path: &Path) -> Result<(), String> {
    let _guard = ACTIVE
        .try_write()
        .map_err(|_| "Wait for the current search to finish.".to_owned())?;
    for suffix in ["", "-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match std::fs::remove_file(name) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => (),
        }
    }
    Ok(())
}

struct State {
    db: Connection,
    pending: usize,
    pending_bytes: usize,
    written: usize,
    text_limit: u32,
}

impl State {
    fn commit(&mut self) -> Result<()> {
        if self.pending > 0 {
            self.db.execute_batch("COMMIT")?;
            if self.pending_bytes > 0 {
                self.written += self.pending;
            }
            self.pending = 0;
            self.pending_bytes = 0;
        }
        Ok(())
    }
}

pub(super) struct Index {
    state: Mutex<State>,
    scope: scope::Scope,
    candidates: Option<(i64, Vec<i64>)>,
    pub hits: AtomicUsize,
    pub failed: AtomicBool,
    pub full: AtomicBool,
    _guard: RwLockReadGuard<'static, ()>,
}

pub(super) enum Lookup {
    Miss,
    Reject,
    Found(Document),
}

pub(super) fn stamp(meta: &Metadata, ocr: &str) -> Option<String> {
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(windows)]
    let identity = {
        use std::os::windows::fs::MetadataExt;
        meta.creation_time()
    };
    Some(format!("{identity:?}/{modified}/{}/{ocr}", meta.len()))
}

fn normalized() -> Fold {
    Fold {
        case_sensitive: false,
        diacritics_sensitive: true,
        turkish: false,
    }
}

// Only use a necessary substring of a mandatory positive rule with the
// same folding as the index. Other rules still reuse the extracted text.
fn required(q: &Query) -> Option<String> {
    if q.any && q.rules.len() != 1
        || q.case_sensitive
        || !q.diacritics_sensitive
        || q.language == "tr"
    {
        return None;
    }
    q.rules
        .iter()
        .filter_map(|rule| {
            // A mixed name/content rule can be satisfied by the name, leaving
            // another rule as the only reason to read a document.
            if !(rule.field == "content" || (rule.field == "name_or_content" && q.rules.len() == 1))
            {
                return None;
            }
            match rule.op.as_str() {
                "expression" if rule.field == "content" => {
                    super::expression::prefilter(&rule.value, grams)
                }
                "contains" | "contains_all" | "words" => grams(&rule.value),
                "contains_any" => alternatives(&rule.value),
                _ => None,
            }
        })
        .take(3)
        .reduce(|a, b| format!("({a}) AND ({b})"))
}

// All alternatives need a safe filter. An omitted short term could be the
// only match. Leave large lists to the matcher instead of growing the query.
fn alternatives(value: &str) -> Option<String> {
    let mut branches = Vec::new();
    for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if branches.len() == 8 {
            return None;
        }
        branches.push(format!("({})", grams(item)?));
    }
    (!branches.is_empty()).then(|| branches.join(" OR "))
}

fn grams(value: &str) -> Option<String> {
    normalized().with_text(value, false, |s| {
        let tokens = s
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| s.len() >= 3);
        let longest = tokens.clone().max_by_key(|s| s.len())?;
        // A long but common word can occur in every document. Intersect
        // trigrams of up to two other required tokens before reading bodies.
        let mut grams = Vec::with_capacity(9);
        for t in std::iter::once(longest)
            .chain(tokens.filter(|t| *t != longest))
            .take(3)
        {
            for offset in [0, (t.len() - 3) / 2, t.len() - 3] {
                let gram = &t[offset..offset + 3];
                if !grams.contains(&gram) {
                    grams.push(gram);
                }
            }
        }
        Some(format!("\"{}\"", grams.join("\" AND \"")))
    })
}

impl Index {
    pub(crate) fn allows_document(&self, path: &Path) -> bool {
        self.scope.allows_document(path)
    }

    pub(crate) fn documents_enabled(&self) -> bool {
        self.scope.documents_enabled()
    }

    pub(super) fn open(path: &Path, q: &Query) -> Option<Self> {
        let scope = q.policy.document_scope();
        if !scope.intersects(&q.roots) {
            return None;
        }
        Self::open_scoped(path, q, scope)
    }

    pub(super) fn open_scoped(path: &Path, q: &Query, scope: scope::Scope) -> Option<Self> {
        let index = Self::connect_scoped(
            path,
            if q.mode == "local" { None } else { required(q) },
            &q.policy,
            scope,
        )?;
        index.start_documents().ok()?;
        Some(index)
    }

    pub(super) fn connect(
        path: &Path,
        word: Option<String>,
        policy: &policy::Policy,
    ) -> Option<Self> {
        Self::connect_scoped(path, word, policy, policy.document_scope())
    }

    fn connect_scoped(
        path: &Path,
        word: Option<String>,
        policy: &policy::Policy,
        scope: scope::Scope,
    ) -> Option<Self> {
        let guard = ACTIVE.try_read().ok()?;
        let dir = path.parent()?;
        std::fs::create_dir_all(dir).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .custom_flags(libc::O_NOFOLLOW)
                .mode(0o600)
                .open(path)
                .ok()?;
        }
        #[cfg(unix)]
        let path = dir.canonicalize().ok()?.join(path.file_name()?);
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .ok()?;
        db.busy_timeout(Duration::from_millis(80)).ok()?;
        let text_limit = policy.configure(&db).ok()?;
        db.execute_batch("PRAGMA journal_mode=DELETE;
            PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS documents(
                id INTEGER PRIMARY KEY AUTOINCREMENT, path BLOB UNIQUE, stamp TEXT, body TEXT, locations BLOB
            );
            CREATE TABLE IF NOT EXISTS passages_v1(id INTEGER PRIMARY KEY, vectors BLOB);
            CREATE TRIGGER IF NOT EXISTS forget_passages AFTER DELETE ON documents BEGIN
                DELETE FROM passages_v1 WHERE id=old.id;
            END;
            CREATE VIRTUAL TABLE IF NOT EXISTS terms USING fts5(
                body, tokenize='trigram case_sensitive 1', content='', contentless_delete=1, detail=none
            );
            CREATE TRIGGER IF NOT EXISTS forget AFTER DELETE ON documents BEGIN
                DELETE FROM terms WHERE rowid=old.id;
            END;").ok()?;
        db.execute_batch(catalog::SCHEMA).ok()?;
        let candidates = word.filter(|_| scope.documents_enabled()).and_then(|word| {
            let last = db
                .query_row("SELECT coalesce(max(id),0) FROM documents", [], |r| {
                    r.get(0)
                })
                .ok()?;
            // FTS5 supplies rowids in order. A compact sorted list avoids
            // allocating and rehashing a second index of candidate IDs.
            let mut query = db
                .prepare("SELECT rowid FROM terms WHERE terms MATCH ? ORDER BY rowid LIMIT 50001")
                .ok()?;
            let rows = query
                .query_map([word], |r| r.get(0))
                .ok()?
                .collect::<Result<Vec<i64>>>()
                .ok()?;
            (rows.len() <= 50000).then_some((last, rows))
        });
        Some(Self {
            scope,
            state: Mutex::new(State {
                db,
                pending: 0,
                pending_bytes: 0,
                written: 0,
                text_limit,
            }),
            candidates,
            hits: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
            full: AtomicBool::new(false),
            _guard: guard,
        })
    }

    // No text write can roll back a filename batch. Use the same reduced
    // page ceiling for direct-search caching and background document reads.
    pub(super) fn start_documents(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.commit()?;
        let limit = state.text_limit;
        state
            .db
            .execute_batch(&format!("PRAGMA max_page_count={limit}"))?;
        let pages: u32 = state.db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let free: u32 = state
            .db
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        if pages.saturating_sub(free) >= limit {
            self.full.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub(super) fn written(&self) -> usize {
        self.state.lock().unwrap().written
    }

    pub(super) fn writable(&self) -> bool {
        !self.failed.load(Ordering::Relaxed) && !self.full.load(Ordering::Relaxed)
    }

    fn write_error(&self, state: &mut State, error: rusqlite::Error) {
        if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
            self.full.store(true, Ordering::Relaxed);
        } else {
            self.failed.store(true, Ordering::Relaxed);
        }
        // SQLITE_FULL may already have rolled back the transaction.
        if !state.db.is_autocommit() {
            let _ = state.db.execute_batch("ROLLBACK");
        }
        state.pending = 0;
        state.pending_bytes = 0;
    }

    pub(super) fn lookup(&self, path: &Path, stamp: &str) -> Lookup {
        if self.failed.load(Ordering::Relaxed) || !self.allows_document(path) {
            return Lookup::Miss;
        }
        let read = || -> Result<Lookup> {
            let state = self.state.lock().unwrap();
            let path = path.as_os_str().as_encoded_bytes();
            let result = if let Some((last, rows)) = &self.candidates {
                // Hybrid can often eliminate the document without fetching
                // its body. New rows have not gone through this prefilter.
                let Some(id) = state
                    .db
                    .prepare_cached("SELECT id FROM documents WHERE path=? AND stamp=?")?
                    .query_row(params![path, stamp], |r| r.get::<_, i64>(0))
                    .optional()?
                else {
                    return Ok(Lookup::Miss);
                };
                if id <= *last && rows.binary_search(&id).is_err() {
                    return Ok(Lookup::Reject);
                }
                state
                    .db
                    .prepare_cached("SELECT body,locations FROM documents WHERE id=?")?
                    .query_row([id], codec::Cached::read)
                    .optional()?
            } else {
                // Local already selected candidates. Validate the stamp and
                // fetch the body in one indexed lookup and one read snapshot.
                state
                    .db
                    .prepare_cached(
                        "SELECT body,locations FROM documents WHERE path=? AND stamp=?",
                    )?
                    .query_row(params![path, stamp], codec::Cached::read)
                    .optional()?
            };
            drop(state);
            Ok(result
                .flatten()
                .and_then(codec::Cached::decode)
                .map_or(Lookup::Miss, Lookup::Found))
        };
        match read() {
            Ok(Lookup::Miss) => Lookup::Miss,
            Ok(hit) => {
                self.hits.fetch_add(1, Ordering::Relaxed);
                hit
            }
            Err(_) => {
                self.failed.store(true, Ordering::Relaxed);
                Lookup::Miss
            }
        }
    }

    pub(super) fn store(&self, path: &Path, stamp: &str, doc: &Document) {
        if !self.writable()
            || doc.locations.incomplete
            || doc.text.len() > MAX_CACHED_TEXT
            || !self.allows_document(path)
        {
            return;
        }
        let Ok(loc) = serde_json::to_vec(&doc.locations) else {
            return;
        };
        let location_bytes = loc.len();
        let loc = codec::pack(&loc).unwrap_or(loc);
        let compressed = codec::pack(doc.text.as_bytes());
        let stored: &dyn rusqlite::ToSql = match &compressed {
            Some(bytes) => bytes,
            None => &doc.text,
        };
        normalized().with_text(&doc.text, false, |body| {
            let mut state = self.state.lock().unwrap();
            if !self.writable() {
                return;
            }
            let mut write = || -> Result<()> {
                // Avoid losing a batch of small documents to one large insert.
                if state.pending_bytes + body.len() + location_bytes > 1024 * 1024 {
                    state.commit()?;
                }
                if state.pending == 0 {
                    state.db.execute_batch("BEGIN IMMEDIATE")?;
                }
                let path = path.as_os_str().as_encoded_bytes();
                state
                    .db
                    .prepare_cached("DELETE FROM documents WHERE path=?")?
                    .execute([path])?;
                state
                    .db
                    .prepare_cached(
                        "INSERT INTO documents(path,stamp,body,locations) VALUES(?,?,?,?)",
                    )?
                    .execute(params![path, stamp, stored, loc])?;
                let id = state.db.last_insert_rowid();
                state
                    .db
                    .prepare_cached("INSERT INTO terms(rowid,body) VALUES(?,?)")?
                    .execute(params![id, body])?;
                state.pending += 1;
                state.pending_bytes += body.len() + location_bytes;
                if state.pending >= 64 || state.pending_bytes >= 1024 * 1024 {
                    state.commit()?;
                }
                Ok(())
            };
            if let Err(e) = write() {
                self.write_error(&mut state, e);
            }
        });
    }

    pub(super) fn finish(&self) {
        let mut state = self.state.lock().unwrap();
        if let Err(e) = state.commit() {
            self.write_error(&mut state, e);
        }
    }
}

// Background maintenance must not deserialize bodies just to establish freshness.
impl Index {
    pub(super) fn current(&self, path: &Path, stamp: &str) -> Result<bool> {
        if !self.allows_document(path) {
            return Ok(false);
        }
        self.state
            .lock()
            .unwrap()
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM documents WHERE path=? AND instr(stamp,?)=1)",
            )?
            .query_row(params![path.as_os_str().as_encoded_bytes(), stamp], |r| {
                r.get(0)
            })
    }

    pub(super) fn remove(&self, path: &Path) -> Result<()> {
        self.state
            .lock()
            .unwrap()
            .db
            .prepare_cached("DELETE FROM documents WHERE path=?")?
            .execute([path.as_os_str().as_encoded_bytes()])?;
        Ok(())
    }

    // Use path components, never string prefixes (Work and Work2 differ).
    // Read bounded pages before mutating the database.
    pub(super) fn prune(
        &self,
        roots: &[std::path::PathBuf],
        all: bool,
        excludes: &policy::Exclusions,
        cancel: &AtomicBool,
    ) -> Result<()> {
        let mut id = 0i64;
        loop {
            let paths = {
                let state = self.state.lock().unwrap();
                let mut stmt = state.db.prepare_cached(
                    "SELECT id,path FROM documents WHERE id>? ORDER BY id LIMIT 256",
                )?;
                let paths = stmt
                    .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?
                    .collect::<Result<Vec<_>>>()?;
                paths
            };
            if paths.is_empty() {
                break;
            }
            for (row, bytes) in paths {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                id = row;
                #[cfg(unix)]
                let path = {
                    use std::os::unix::ffi::OsStringExt;
                    std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes))
                };
                #[cfg(not(unix))]
                let path = match String::from_utf8(bytes) {
                    Ok(p) => std::path::PathBuf::from(p),
                    Err(_) => continue,
                };
                if roots.iter().any(|r| path.starts_with(r))
                    && (all
                        || excludes.excludes(&path, false)
                        || !path.symlink_metadata().is_ok_and(|m| m.is_file()))
                {
                    self.remove(&path)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn stats(path: &Path) -> (u64, u64, u64, Vec<String>) {
    let (documents, bytes, entries, ready, _) = refresh_stats(path);
    (documents, bytes, entries, ready)
}

#[cfg(test)]
pub(crate) fn refresh_stats(path: &Path) -> (u64, u64, u64, Vec<String>, Vec<String>) {
    let p = read_progress(path, false);
    (p.documents, p.bytes, p.entries, p.ready, p.interrupted)
}

#[derive(Default)]
pub(super) struct DatabaseProgress {
    pub documents: u64,
    pub bytes: u64,
    pub reusable_bytes: u64,
    pub entries: u64,
    pub ready: Vec<String>,
    pub interrupted: Vec<String>,
}

pub(super) fn read_progress(path: &Path, brief: bool) -> DatabaseProgress {
    let Ok(meta) = path.symlink_metadata() else {
        return Default::default();
    };
    if !meta.is_file() {
        return Default::default();
    }
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| {
            db.busy_timeout(Duration::from_millis(50))?;
            let docs = if brief {
                0
            } else {
                db.query_row("SELECT count(*) FROM documents", [], |r| r.get::<_, i64>(0))? as u64
            };
            let mut ready = Vec::new();
            let mut entries = 0u64;
            if let Ok(mut stmt) = db.prepare("SELECT root,entries FROM scopes WHERE ready=1") {
                for row in
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                {
                    let (root, n) = row?;
                    ready.push(root);
                    entries += n as u64;
                }
            }
            // Older indexes have no refresh marker. Only their incomplete
            // filename snapshots can be identified during the upgrade.
            let pending = db
                .prepare("SELECT root FROM pending_refresh")
                .or_else(|_| db.prepare("SELECT root FROM scopes WHERE ready=0"));
            let mut interrupted = Vec::new();
            if let Ok(mut stmt) = pending {
                for root in stmt.query_map([], |r| r.get(0))? {
                    interrupted.push(root?);
                }
            }
            // These pragmas read page metadata without walking the free
            // list or scanning tables. A concurrent refresh may resize
            // the file between stat and this read.
            let reusable_bytes = db
                .query_row(
                    "SELECT freelist_count * page_size
                     FROM pragma_freelist_count, pragma_page_size",
                    [],
                    |r| Ok(r.get::<_, i64>(0)? as u64),
                )
                .unwrap_or(0)
                .min(meta.len());
            Ok(DatabaseProgress {
                documents: docs,
                bytes: meta.len(),
                reusable_bytes,
                entries,
                ready,
                interrupted,
            })
        })
        // Keep the on-disk total visible even when a writer holds the lock.
        .unwrap_or_else(|_| DatabaseProgress {
            bytes: meta.len(),
            ..Default::default()
        })
}

impl Index {
    pub(super) fn passages(&self, path: &Path, stamp: &str) -> Option<Vec<u8>> {
        if !self.allows_document(path) {
            return None;
        }
        let state = self.state.lock().unwrap();
        let mut read = state
            .db
            .prepare_cached(
                "SELECT vectors FROM passages_v1 JOIN documents USING(id) WHERE path=? AND stamp=?",
            )
            .ok()?;
        read.query_row(params![path.as_os_str().as_encoded_bytes(), stamp], |r| {
            r.get(0)
        })
        .ok()
    }

    pub(super) fn save_passages(&self, path: &Path, stamp: &str, bytes: &[u8]) {
        if !self.writable() || !self.allows_document(path) {
            return;
        }
        let mut state = self.state.lock().unwrap();
        let result=state.db.execute("INSERT OR REPLACE INTO passages_v1(id,vectors) SELECT id,? FROM documents WHERE path=? AND stamp=?",
            params![bytes,path.as_os_str().as_encoded_bytes(),stamp]);
        if let Err(e) = result {
            self.write_error(&mut state, e);
        }
    }
}

#[cfg(test)]
mod prefilter_tests {
    use super::*;
    use crate::matcher::content::expression::Expression;

    fn request(value: &str) -> Query {
        serde_json::from_value(serde_json::json!({
            "roots": [], "mode":"local", "any":false, "hidden":false, "packages":false,
            "case_sensitive":false, "max_depth":100,
            "rules":[{"field":"content","op":"expression","value":value}]
        }))
        .unwrap()
    }

    #[test]
    fn selective_queries_preserve_all_safe_alternatives_and_fragment_order() {
        use crate::matcher::content::maintenance::build_fixture;
        let _guard = TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(FILE);
        let root = dir.path().join("files");
        std::fs::create_dir(&root).unwrap();
        for (name, text) in [
            ("atlas-annual.TXT", "annual\nATLAS"),
            ("annual-report.md", "Annual report"),
            ("other.csv", "it"),
        ] {
            std::fs::write(root.join(name), text).unwrap();
        }
        build_fixture(&db, std::slice::from_ref(&root), Default::default());
        let mut q = request("annual");
        q.roots.push(root.to_string_lossy().into_owned());
        q.index_file = Some(db);
        q.local_index = true;
        let read = |q: &Query| {
            let mut names = vec![];
            catalog::read(q, &std::sync::Arc::new(AtomicBool::new(false)), |_, p| {
                names.push(p.file_name().unwrap().to_string_lossy().into_owned());
                true
            })
            .unwrap();
            names.sort();
            names
        };
        for (field, op) in [
            ("name", "words"),
            ("name", "contains_all"),
            ("content", "contains"),
        ] {
            q.rules[0].field = field.into();
            q.rules[0].op = op.into();
            q.rules[0].value = "Annual atlas".into();
            assert_eq!(read(&q), ["atlas-annual.TXT"]);
        }
        q.rules[0].op = "contains_any".into();
        q.rules[0].value = "atlas, report".into();
        assert_eq!(read(&q), ["annual-report.md", "atlas-annual.TXT"]);
        q.rules.push(request("report").rules.remove(0));
        assert_eq!(read(&q), ["annual-report.md"]);
        q.rules.pop();
        q.rules[0].value = "atlas, it".into();
        assert!(required(&q).is_none());
        assert_eq!(read(&q).len(), 3);
        q.rules[0].field = "extension".into();
        q.rules[0].op = "equals_any".into();
        q.rules[0].value = " Txt, , CSV,txt,".into();
        assert_eq!(read(&q), ["atlas-annual.TXT", "other.csv"]);
        q.case_sensitive = true;
        assert_eq!(
            read(&q).len(),
            4,
            "fall back to the full catalog including its root"
        );
    }

    #[test]
    fn every_expression_match_survives_trigram_selection() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE VIRTUAL TABLE terms USING fts5(
            body,tokenize='trigram case_sensitive 1',content='',detail=none);",
        )
        .unwrap();
        let texts = [
            "annual \nreport",
            "annual report draft",
            "book tax",
            "tax on the book",
            "tax fees due",
            "tax",
            "book",
            "it tax",
            "cafÉ tax",
            "travel",
            "unrelated",
        ];
        for text in texts {
            normalized()
                .with_text(text, false, |s| {
                    db.execute("INSERT INTO terms VALUES(?)", [s])
                })
                .unwrap();
        }
        for value in [
            r#"("Annual report" AND NOT draft) OR book NEAR/2 tax"#,
            "tax AND (fee OR NOT book)",
            "tax NEAR/0 it",
            "tax OR travel",
            "tax AND café",
            "NOT (draft OR fees) AND tax",
            "(tax OR book) AND NOT (fees AND due)",
        ] {
            let sql = required(&request(value)).unwrap();
            let matches = db
                .prepare("SELECT rowid FROM terms WHERE terms MATCH ?")
                .unwrap()
                .query_map([&sql], |r| r.get::<_, i64>(0).map(|n| n as usize))
                .unwrap()
                .collect::<Result<Vec<_>>>()
                .unwrap();
            assert!(
                !matches.contains(&texts.len()),
                "irrelevant text for {value}"
            );
            let expr = Expression::compile(value, &normalized()).unwrap();
            let mut found = false;
            for (i, text) in texts.iter().enumerate() {
                if normalized()
                    .with_text(text, false, |s| {
                        expr.visit(s, &AtomicBool::new(false), false, |_| {})
                    })
                    .is_some()
                {
                    found = true;
                    assert!(
                        matches.contains(&(i + 1)),
                        "{value} filtered out {text} with {sql}"
                    );
                }
            }
            assert!(found, "{value} must exercise a positive case");
        }
    }

    #[test]
    fn unsafe_expressions_and_fold_modes_bypass_fts() {
        for value in [
            "NOT book",
            "book OR NOT tax",
            "it OR tax",
            "旅行 OR book",
            "tax OR (book OR it)",
        ] {
            assert!(required(&request(value)).is_none(), "{value}");
        }
        let mut q = request("tax AND book");
        q.language = "tr".into();
        assert!(required(&q).is_none());
        q.language.clear();
        q.case_sensitive = true;
        assert!(required(&q).is_none());
        q.case_sensitive = false;
        q.diacritics_sensitive = false;
        assert!(required(&q).is_none());
        q.diacritics_sensitive = true;
        q.any = true;
        q.rules.push(q.rules[0].clone());
        assert!(required(&q).is_none());
    }
}

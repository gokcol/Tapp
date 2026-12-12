//! Opt-in local content index. The walk remains authoritative for visibility,
//! file identity, access rights and rule evaluation.
pub(crate) mod catalog;
pub(crate) mod policy;
use super::{Document, Fold};
use crate::search::Query;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::{
    collections::HashSet,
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
}

pub(super) struct Index {
    state: Mutex<State>,
    candidates: Option<(i64, HashSet<i64>)>,
    pub hits: AtomicUsize,
    pub failed: AtomicBool,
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
    let value = q.rules.iter().find(|r| {
        matches!(r.field.as_str(), "content" | "name_or_content")
            && matches!(r.op.as_str(), "contains" | "contains_all" | "words")
    })?;
    // In a mixed name/content search another rule might be the one that
    // actually needs a read, even if this rule was satisfied by the name.
    if value.field == "name_or_content" && q.rules.len() != 1 {
        return None;
    }
    grams(&value.value)
}

fn grams(value: &str) -> Option<String> {
    normalized().with_text(value, false, |s| {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| s.len() >= 3)
            .max_by_key(|s| s.len())
            .map(|t| {
                // detail=none stores just document ids. Intersect up to
                // three trigrams to reduce reads for common prefixes.
                let mut grams = vec![
                    &t[..3],
                    &t[(t.len() - 3) / 2..(t.len() - 3) / 2 + 3],
                    &t[t.len() - 3..],
                ];
                grams.dedup();
                format!("\"{}\"", grams.join("\" AND \""))
            })
    })
}

impl Index {
    pub(super) fn open(path: &Path, q: &Query) -> Option<Self> {
        Self::connect(
            path,
            if q.mode == "local" { None } else { required(q) },
            &q.policy,
        )
    }

    pub(super) fn connect(
        path: &Path,
        word: Option<String>,
        policy: &policy::Policy,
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
        policy.configure(&db).ok()?;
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
        let candidates = word.and_then(|word| {
            let last = db
                .query_row("SELECT coalesce(max(id),0) FROM documents", [], |r| {
                    r.get(0)
                })
                .ok()?;
            let mut query = db
                .prepare("SELECT rowid FROM terms WHERE terms MATCH ? LIMIT 50001")
                .ok()?;
            let rows = query
                .query_map([word], |r| r.get(0))
                .ok()?
                .collect::<Result<HashSet<i64>>>()
                .ok()?;
            (rows.len() <= 50000).then_some((last, rows))
        });
        Some(Self {
            state: Mutex::new(State { db, pending: 0 }),
            candidates,
            hits: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
            _guard: guard,
        })
    }

    pub(super) fn lookup(&self, path: &Path, stamp: &str) -> Lookup {
        if self.failed.load(Ordering::Relaxed) {
            return Lookup::Miss;
        }
        let read = || -> Result<Lookup> {
            let state = self.state.lock().unwrap();
            let mut query = state
                .db
                .prepare_cached("SELECT id FROM documents WHERE path=? AND stamp=?")?;
            let Some(id) = query
                .query_row(params![path.as_os_str().as_encoded_bytes(), stamp], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
            else {
                return Ok(Lookup::Miss);
            };
            if let Some((last, rows)) = &self.candidates {
                if id <= *last && !rows.contains(&id) {
                    return Ok(Lookup::Reject);
                }
            }
            let (text, bytes) = state
                .db
                .prepare_cached("SELECT body,locations FROM documents WHERE id=?")?
                .query_row([id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })?;
            drop(query);
            drop(state);
            Ok(match serde_json::from_slice(&bytes) {
                Ok(locations) => Lookup::Found(Document { text, locations }),
                Err(_) => Lookup::Miss,
            })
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
        if self.failed.load(Ordering::Relaxed) || doc.text.len() > 4 * 1024 * 1024 {
            return;
        }
        let Ok(loc) = serde_json::to_vec(&doc.locations) else {
            return;
        };
        normalized().with_text(&doc.text, false, |body| {
            let mut state = self.state.lock().unwrap();
            let mut write = || -> Result<()> {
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
                    .execute(params![path, stamp, doc.text, loc])?;
                let id = state.db.last_insert_rowid();
                state
                    .db
                    .prepare_cached("INSERT INTO terms(rowid,body) VALUES(?,?)")?
                    .execute(params![id, body])?;
                state.pending += 1;
                if state.pending >= 64 {
                    state.db.execute_batch("COMMIT")?;
                    state.pending = 0;
                }
                Ok(())
            };
            if write().is_err() {
                self.failed.store(true, Ordering::Relaxed);
                let _ = state.db.execute_batch("ROLLBACK");
                state.pending = 0;
            }
        });
    }

    pub(super) fn finish(&self) {
        let mut state = self.state.lock().unwrap();
        if state.pending > 0 && state.db.execute_batch("COMMIT").is_err() {
            self.failed.store(true, Ordering::Relaxed);
        }
        state.pending = 0;
    }
}

// Background maintenance must not deserialize bodies just to establish freshness.
impl Index {
    pub(super) fn current(&self, path: &Path, stamp: &str) -> Result<bool> {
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

pub(crate) fn stats(path: &Path) -> (u64, u64, u64, Vec<String>) {
    let Ok(meta) = path.symlink_metadata() else {
        return (0, 0, 0, Vec::new());
    };
    if !meta.is_file() {
        return (0, 0, 0, Vec::new());
    }
    let (documents, entries, ready) =
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| {
                db.busy_timeout(Duration::from_millis(50))?;
                let docs = db
                    .query_row("SELECT count(*) FROM documents", [], |r| r.get::<_, i64>(0))?
                    as u64;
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
                Ok((docs, entries, ready))
            })
            .unwrap_or_default();
    (documents, meta.len(), entries, ready)
}

impl Index {
    pub(super) fn passages(&self, path: &Path, stamp: &str) -> Option<Vec<u8>> {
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
        if self.failed.load(Ordering::Relaxed) {
            return;
        }
        let state = self.state.lock().unwrap();
        let result=state.db.execute("INSERT OR REPLACE INTO passages_v1(id,vectors) SELECT id,? FROM documents WHERE path=? AND stamp=?",
            params![bytes,path.as_os_str().as_encoded_bytes(),stamp]);
        if result.is_err() {
            self.failed.store(true, Ordering::Relaxed);
        }
    }
}

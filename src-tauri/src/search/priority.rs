//! Prioritize a few OS content hits without waiting for the OS service.
//! These are hints only. Apply all the same checks as the direct walk.
use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{sync_channel, Receiver},
};

pub(super) fn term(q: &Query) -> Option<String> {
    q.rules
        .iter()
        .filter(|r| {
            matches!(r.field.as_str(), "content" | "name_or_content")
                && matches!(
                    r.op.as_str(),
                    "contains" | "contains_any" | "contains_all" | "words"
                )
        })
        .flat_map(|r| r.value.split(|c: char| !c.is_alphanumeric()))
        .filter(|s| s.chars().count() >= 2 && s.len() <= 64)
        .max_by_key(|s| s.len())
        .map(String::from)
}

pub(super) fn sql(root: &str, term: Option<&str>) -> String {
    let base = "SELECT System.ItemPathDisplay FROM SYSTEMINDEX";
    match term {
        Some(word) => format!(
            r#"{base} WHERE SCOPE='file:{}' AND CONTAINS(System.Search.Contents, '"{word}*"')"#,
            root.replace('\\', "/").replace('\'', "''")
        ),
        None => base.to_owned(),
    }
}

fn fingerprint(path: &Path) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    h.finish()
}

pub(super) struct Hints {
    rx: Receiver<PathBuf>,
    stop: Arc<AtomicBool>,
    visited: HashSet<u64>,
    dirs: HashMap<PathBuf, bool>,
}

impl Drop for Hints {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Hints {
    pub(super) fn start(root: &Path, q: &Query) -> Option<Self> {
        if q.mode != "hybrid"
            || !cfg!(any(windows, target_os = "macos"))
            || !root
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && !m.is_symlink())
        {
            return None;
        }
        let word = term(q)?;
        let root = root.to_str()?.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let (tx, rx) = sync_channel(128);
        std::thread::spawn(move || {
            let mut remaining = 128;
            let _ = index(&root, Some(&word), &cancel, |p| {
                remaining -= 1;
                tx.try_send(p.to_owned()).is_ok() && remaining > 0
            });
        });
        Some(Self {
            rx,
            stop,
            visited: HashSet::new(),
            dirs: HashMap::new(),
        })
    }

    pub(super) fn next(
        &mut self,
        root: &Path,
        q: &Query,
        docs: &DocumentScan,
    ) -> Result<Option<(PathBuf, Metadata)>, ()> {
        if self.visited.len() >= 16384 {
            return Err(());
        }
        loop {
            let path = match self.rx.try_recv() {
                Ok(p) => p,
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(None),
                Err(_) => return Err(()),
            };
            // Fingerprint collisions only suppress hints, never walk results.
            if self.visited.contains(&fingerprint(&path)) || !docs.matcher.could_match_path(&path) {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            if rel
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
                || rel.components().count() > q.max_depth
                || system_tree(root, &path)
                || !visible_parents(&path, root, q, &mut self.dirs)
            {
                continue;
            }
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            if meta.is_file() && !excluded(&path, &meta, q) {
                return Ok(Some((path, meta)));
            }
        }
    }

    pub(super) fn remember(&mut self, path: &Path) {
        self.visited.insert(fingerprint(path));
    }
}

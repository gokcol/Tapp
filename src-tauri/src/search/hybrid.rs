//! Hybrid filename searches walk immediately. The native index may suggest
//! early hits, but a slow, absent or incomplete provider never gates the walk.
use super::*;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
};

const MAX_HINTS: usize = 128;
const REMEMBER: usize = 8192;

// One OS request at a time, even when a search is replaced or many small
// roots finish before the OS service acknowledges cancellation.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Worker;
impl Drop for Worker {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

pub(super) struct Names {
    rx: Receiver<PathBuf>,
    stop: Arc<AtomicBool>,
    walked: HashSet<u64>,
    dirs: HashMap<PathBuf, bool>,
}

impl Drop for Names {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn fingerprint(path: &Path) -> u64 {
    let mut hash = DefaultHasher::new();
    path.hash(&mut hash);
    hash.finish()
}

impl Names {
    fn channel() -> (Self, SyncSender<PathBuf>) {
        let (tx, rx) = sync_channel(MAX_HINTS);
        (
            Self {
                rx,
                stop: Arc::new(AtomicBool::new(false)),
                walked: HashSet::new(),
                dirs: HashMap::new(),
            },
            tx,
        )
    }

    pub(super) fn start(root: &str, q: &Query, matcher: &Arc<Matcher>) -> Option<Self> {
        if q.mode != "hybrid"
            || matcher.has_content()
            || !cfg!(any(windows, target_os = "macos"))
            || !Path::new(root)
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && !m.is_symlink())
            || BUSY.swap(true, Ordering::Acquire)
        {
            return None;
        }
        let worker = Worker;
        let (names, tx) = Self::channel();
        let stop = names.stop.clone();
        let root = root.to_owned();
        let matcher = matcher.clone();
        std::thread::Builder::new()
            .spawn(move || {
                let _guard = worker;
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let mut remaining = MAX_HINTS;
                let _ = index(&root, None, &stop, |path| {
                    if !matcher.could_match_path(path) {
                        return true;
                    }
                    remaining -= 1;
                    tx.try_send(path.to_owned()).is_ok() && remaining > 0
                });
            })
            .ok()?;
        Some(names)
    }

    pub(super) fn remember(&mut self, path: &Path) {
        self.walked.insert(fingerprint(path));
    }

    // At most one metadata check per walk step. A hash collision can only
    // suppress an early suggestion, never the filesystem result. In the other
    // direction, the main result collector tracks exact paths for index hits.
    pub(super) fn next(
        &mut self,
        root: &Path,
        q: &Query,
        matcher: &Matcher,
    ) -> Result<Option<FileEntry>, ()> {
        if self.walked.len() >= REMEMBER {
            return Err(());
        }
        let path = match self.rx.try_recv() {
            Ok(p) => p,
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => return Err(()),
        };
        let Ok(relative) = path.strip_prefix(root) else {
            return Ok(None);
        };
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || self.walked.contains(&fingerprint(&path))
        {
            return Ok(None);
        }
        // Preserve the user's spelling of the root, including separators on
        // Windows, so the later walk emits the exact same display path.
        let path = root.join(relative);
        Ok(indexed_entry(&path, root, q, matcher, &mut self.dirs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::tests::query;

    #[test]
    fn a_late_hint_cannot_repeat_a_walk_hit_or_escape_its_scope() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("scope");
        let hit = root.join("report.PDF");
        let hidden = root.join(".hidden/report.pdf");
        let too_deep = root.join("sub/deep/report.pdf");
        let package = root.join("X.app/report.pdf");
        let outside = temp.path().join("other.pdf");
        for path in [&hit, &hidden, &too_deep, &package, &outside] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "test").unwrap();
        }
        let mut q = query(root.to_string_lossy().into_owned());
        q.mode = "hybrid".into();
        q.max_depth = 2;
        q.rules.push(Rule {
            field: "extension".into(),
            op: "equals".into(),
            value: "pdf".into(),
        });
        let matcher = validate(&q).unwrap();
        let (mut names, tx) = Names::channel();
        // While the provider is still pending, there is nothing to consume.
        assert!(names.next(&root, &q, &matcher).unwrap().is_none());
        tx.try_send(hit.clone()).unwrap();
        let file = names.next(&root, &q, &matcher).unwrap().unwrap();
        assert_eq!(file.path, hit.to_str().unwrap());
        names.remember(&hit);
        for path in [
            hit,
            root.clone(),
            hidden,
            too_deep,
            package,
            outside,
            root.join("../other.pdf"),
            root.join("stale.pdf"),
        ] {
            tx.try_send(path).unwrap();
            assert!(names.next(&root, &q, &matcher).unwrap().is_none());
        }
        drop(tx);
        assert!(names.next(&root, &q, &matcher).is_err());
    }

    #[test]
    fn dropping_the_walk_signals_the_provider_and_bounds_its_queue() {
        let (names, tx) = Names::channel();
        let cancel = names.stop.clone();
        for _ in 0..MAX_HINTS {
            tx.try_send(PathBuf::new()).unwrap();
        }
        assert!(tx.try_send(PathBuf::new()).is_err());
        drop(names);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(tx.try_send(PathBuf::new()).is_err());
    }
}

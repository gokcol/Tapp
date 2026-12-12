//! A single cancellable, opt-in indexer. Watches run only while the app
//! runs. Install watches before the first sweep to cover concurrent edits.
use super::{
    local::{self, Index},
    supported, Document,
};
use crate::search::{hidden_flag, package, system_tree, trash_dir};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, RecvTimeoutError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tauri::Manager;

#[derive(Clone, Default, serde::Serialize)]
pub(crate) struct Progress {
    running: bool,
    watching: usize,
    checked: usize,
    updated: usize,
    skipped: usize,
    documents: u64,
    bytes: u64,
    error: String,
}
type Shared = Arc<Mutex<Progress>>;

struct Worker {
    cancel: Arc<AtomicBool>,
    task: JoinHandle<()>,
}
#[derive(Default)]
pub(crate) struct Service {
    worker: Mutex<Option<Worker>>,
    status: Shared,
}
impl Service {
    pub(crate) fn cancel(&self) {
        if let Some(worker) = self.worker.lock().unwrap().as_ref() {
            worker.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn change(
        &self,
        db: PathBuf,
        watch: Vec<PathBuf>,
        refresh: Vec<PathBuf>,
        forget: Vec<PathBuf>,
        clear: bool,
    ) -> Result<(), String> {
        let mut active = self.worker.lock().unwrap();
        if let Some(old) = active.take() {
            old.cancel.store(true, Ordering::Relaxed);
            old.task
                .join()
                .map_err(|_| "The previous index worker stopped unexpectedly.")?;
        }
        let status = self.status.clone();
        *status.lock().unwrap() = Progress::default();
        if clear {
            return local::clear(&db);
        }
        if !forget.is_empty() && db.exists() {
            Index::connect(&db, None)
                .ok_or("Cannot open index.")?
                .prune(&forget, true, &AtomicBool::new(false))
                .map_err(|e| e.to_string())?;
        }
        if watch.is_empty() && refresh.is_empty() {
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        status.lock().unwrap().running = true;
        let task = thread::spawn(move || {
            let result = maintain(&db, watch, refresh, &stop, &status);
            let mut p = status.lock().unwrap();
            p.running = false;
            p.watching = 0;
            if let Err(e) = result {
                p.error = e;
            }
        });
        *active = Some(Worker { cancel, task });
        Ok(())
    }
}

fn database(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join(local::FILE))
}

#[tauri::command]
pub(crate) async fn index_status(app: tauri::AppHandle) -> Result<Progress, String> {
    let db = database(&app)?;
    let mut p = app.state::<Service>().status.lock().unwrap().clone();
    (p.documents, p.bytes) = tauri::async_runtime::spawn_blocking(move || local::stats(&db))
        .await
        .map_err(|e| e.to_string())?;
    Ok(p)
}

#[tauri::command]
pub(crate) async fn manage_index(
    app: tauri::AppHandle,
    watch: Vec<PathBuf>,
    refresh: Vec<PathBuf>,
    forget: Vec<PathBuf>,
) -> Result<(), String> {
    let db = database(&app)?;
    if watch.iter().chain(&refresh).chain(&forget).any(|r| {
        !r.is_absolute()
            || r.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
    }) {
        return Err("Choose absolute folders.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Service>()
            .change(db, watch, refresh, forget, false)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn clear_document_index(app: tauri::AppHandle) -> Result<(), String> {
    let db = database(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Service>()
            .change(db, vec![], vec![], vec![], true)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn allowed(root: &Path, path: &Path, meta: &std::fs::Metadata) -> bool {
    !meta.is_symlink()
        && (path == root
            || (!hidden_flag(meta)
                && !path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                && !system_tree(root, path)
                && !(meta.is_dir() && (package(path) || trash_dir(path)))))
}

fn eligible(root: &Path, path: &Path) -> bool {
    if !path.starts_with(root) {
        return false;
    }
    let mut dir = root.to_path_buf();
    if !dir
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        return false;
    }
    for c in path.strip_prefix(root).unwrap().components() {
        let std::path::Component::Normal(name) = c else {
            return false;
        };
        dir.push(name);
        if !dir
            .symlink_metadata()
            .is_ok_and(|m| allowed(root, &dir, &m))
        {
            return false;
        }
    }
    true
}

fn refresh_file(index: &Index, path: &Path, stop: &AtomicBool, status: &Shared) {
    let read = || -> Result<bool, &'static str> {
        let meta = path.symlink_metadata().map_err(|_| "unreadable")?;
        let (file, actual) = Document::open(path, &meta)?;
        // Any matching OCR language stamp is fresher than a plain refresh.
        let key = local::stamp(&actual, "").ok_or("unreadable")?;
        if index.current(path, &key).map_err(|_| "busy")? {
            return Ok(false);
        }
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .ok_or("invalid")?
            .to_ascii_lowercase();
        let doc = Document::read(&file, &actual, &ext, "", stop)?;
        if stop.load(Ordering::Relaxed)
            || file
                .metadata()
                .ok()
                .and_then(|m| local::stamp(&m, ""))
                .as_ref()
                != Some(&key)
        {
            return Err("changed");
        }
        index.store(path, &key, &doc);
        Ok(!index.failed.load(Ordering::Relaxed) && doc.text.len() <= 4 * 1024 * 1024)
    };
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or(Err("unreadable"));
    if matches!(result,Err(e) if !matches!(e,"cancelled"|"changed"|"busy")) {
        let _ = index.remove(path);
    }
    let mut p = status.lock().unwrap();
    p.checked += 1;
    match result {
        Ok(true) => p.updated += 1,
        Err(_) => p.skipped += 1,
        _ => (),
    }
}

fn sweep(
    db: &Path,
    roots: &[PathBuf],
    changes: Option<HashSet<PathBuf>>,
    stop: &AtomicBool,
    status: &Shared,
) -> Result<(), String> {
    let index = Index::connect(db, None).ok_or("Cannot open the local index.")?;
    if let Some(paths) = changes {
        for path in paths {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if !supported(&path, false) {
                continue;
            }
            if roots.iter().any(|root| eligible(root, &path)) {
                refresh_file(&index, &path, stop, status);
            } else if roots.iter().any(|root| path.starts_with(root)) {
                index.remove(&path).map_err(|e| e.to_string())?;
            }
        }
    } else {
        for root in roots {
            if !root
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && !m.is_symlink())
            {
                status.lock().unwrap().error = "An index folder is unavailable.".into();
                continue;
            }
            let walk = walkdir::WalkDir::new(root)
                .follow_links(false)
                .follow_root_links(false)
                .max_depth(1000)
                .into_iter()
                .filter_entry(|item| {
                    if item.file_type().is_file() && !supported(item.path(), false) {
                        return false;
                    }
                    item.metadata()
                        .is_ok_and(|m| allowed(root, item.path(), &m))
                });
            for item in walk {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match item {
                    Ok(item) if item.file_type().is_file() => {
                        refresh_file(&index, item.path(), stop, status)
                    }
                    Err(_) => status.lock().unwrap().skipped += 1,
                    _ => (),
                }
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            index.finish();
            index
                .prune(std::slice::from_ref(root), false, stop)
                .map_err(|e| e.to_string())?;
        }
    }
    index.finish();
    if index.failed.load(Ordering::Relaxed) {
        return Err("Index full or busy. Try Refresh again.".into());
    }
    Ok(())
}

fn maintain(
    db: &Path,
    watch: Vec<PathBuf>,
    refresh: Vec<PathBuf>,
    stop: &AtomicBool,
    status: &Shared,
) -> Result<(), String> {
    let (tx, rx) = sync_channel(128);
    let overflow = Arc::new(AtomicBool::new(false));
    let dropped = overflow.clone();
    let own = db.parent().map(Path::to_owned);
    let mut watcher = if watch.is_empty() {
        None
    } else {
        Some(
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(e) = &event {
                    if e.kind.is_access()
                        || (!e.paths.is_empty()
                            && e.paths.iter().all(|p| {
                                p.parent() == own.as_deref()
                                    && p.file_name().is_some_and(|s| {
                                        s.to_string_lossy().starts_with(local::FILE)
                                    })
                            }))
                    {
                        return;
                    }
                }
                if tx.try_send(event).is_err() {
                    dropped.store(true, Ordering::Relaxed);
                }
            })
            .map_err(|e| e.to_string())?,
        )
    };
    let mut roots = refresh;
    if let Some(w) = watcher.as_mut() {
        for root in &watch {
            if !root
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir() && !m.is_symlink())
                || w.watch(root, RecursiveMode::Recursive).is_err()
            {
                status.lock().unwrap().error =
                    "A folder cannot be watched. Use Refresh to retry.".into();
            } else {
                status.lock().unwrap().watching += 1;
                if !roots.contains(root) {
                    roots.push(root.clone());
                }
            }
        }
    }
    if !roots.is_empty() {
        sweep(db, &roots, None, stop, status)?;
    }
    status.lock().unwrap().running = false;
    if status.lock().unwrap().watching == 0 {
        return Ok(());
    }
    while !stop.load(Ordering::Relaxed) {
        let first = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        // Coalesce editor save bursts, renames and directory moves.
        for _ in 0..6 {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        let mut changed = HashSet::new();
        let mut full = overflow.swap(false, Ordering::Relaxed);
        for event in std::iter::once(first).chain(rx.try_iter().take(128)) {
            let Ok(event) = event else {
                full = true;
                continue;
            };
            if event.need_rescan() || event.paths.is_empty() {
                full = true;
            }
            for path in event.paths {
                if path.is_dir() || (!path.exists() && !supported(&path, false)) {
                    full = true;
                } else if supported(&path, false) {
                    changed.insert(path);
                }
            }
        }
        if !full && changed.is_empty() {
            continue;
        }
        status.lock().unwrap().running = true;
        let result = sweep(db, &watch, (!full).then_some(changed), stop, status);
        let mut p = status.lock().unwrap();
        p.running = false;
        if let Err(e) = result {
            p.error = e;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn refresh_tracks_changes_and_forgets_only_selected_roots() {
        let _guard = local::TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(local::FILE);
        let roots = ["Work", "Work2"].map(|s| dir.path().join(s));
        for root in &roots {
            fs::create_dir(root).unwrap();
            fs::write(root.join("a.txt"), "old words").unwrap();
            fs::write(root.join(".hidden.txt"), "secret").unwrap();
            fs::write(root.join("a.bin"), "junk").unwrap();
        }
        let stop = AtomicBool::new(false);
        let p = Shared::default();
        sweep(&db, &roots, None, &stop, &p).unwrap();
        assert_eq!(local::stats(&db).0, 2);
        assert_eq!(p.lock().unwrap().updated, 2);
        fs::write(roots[0].join("a.txt"), "new words with new length").unwrap();
        sweep(&db, &roots, None, &stop, &p).unwrap();
        assert_eq!(p.lock().unwrap().updated, 3);
        let service = Service::default();
        service
            .change(db.clone(), vec![], vec![], vec![roots[0].clone()], false)
            .unwrap();
        assert_eq!(local::stats(&db).0, 1);
        fs::remove_file(roots[1].join("a.txt")).unwrap();
        sweep(&db, &roots[1..], None, &stop, &p).unwrap();
        assert_eq!(local::stats(&db).0, 0);
    }

    #[test]
    #[ignore = "needs working native file notifications"]
    fn native_watcher() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let root = dir.path().join("watched");
        #[cfg(not(windows))]
        let root = dir.path().canonicalize().unwrap().join("watched");
        fs::create_dir(&root).unwrap();
        let db = dir.path().join(local::FILE);
        let service = Service::default();
        service
            .change(db.clone(), vec![root.clone()], vec![], vec![], false)
            .unwrap();
        let wait = |pred: &dyn Fn() -> bool| {
            for _ in 0..120 {
                if pred() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            panic!("Timed out. {}", service.status.lock().unwrap().error);
        };
        wait(&|| service.status.lock().unwrap().watching > 0);
        let doc = root.join("file.txt");
        fs::write(&doc, "initial").unwrap();
        wait(&|| local::stats(&db).0 == 1);
        fs::write(&doc, "a longer document").unwrap();
        wait(&|| service.status.lock().unwrap().updated >= 2);
        fs::rename(&doc, root.join("new.txt")).unwrap();
        wait(&|| service.status.lock().unwrap().updated >= 3 && local::stats(&db).0 == 1);
        fs::remove_file(root.join("new.txt")).unwrap();
        wait(&|| local::stats(&db).0 == 0);
        service.change(db, vec![], vec![], vec![], false).unwrap();
    }
}

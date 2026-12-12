//! A single cancellable, opt-in indexer. Watches run only while the app
//! runs. Install watches before the first sweep to cover concurrent edits.
use super::{
    local::{
        self,
        policy::{Exclusions, Policy},
        Index,
    },
    supported, Document, DOCUMENT_EXTENSIONS,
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
    time::{Duration, Instant},
};
use tauri::Manager;

#[derive(Clone, Default, serde::Serialize)]
pub(crate) struct Progress {
    running: bool,
    watching: usize,
    checked: usize,
    updated: usize,
    skipped: usize,
    entries: u64,
    ready: Vec<String>,
    paused: bool,
    waiting: bool,
    files: usize,
    documents: u64,
    bytes: u64,
    error: String,
}
type Shared = Arc<Mutex<Progress>>;

struct Worker {
    cancel: Arc<AtomicBool>,
    task: JoinHandle<()>,
}
struct Schedule {
    policy: Policy,
    excludes: Exclusions,
    activity: Arc<Mutex<Instant>>,
}
impl Schedule {
    fn new(policy: Policy, activity: Arc<Mutex<Instant>>) -> Result<Self, String> {
        let excludes = policy.exclusions()?;
        Ok(Self {
            policy,
            excludes,
            activity,
        })
    }
    fn yield_until_idle(&self, index: &Index, stop: &AtomicBool, status: &Shared) {
        let mut paused = false;
        while !stop.load(Ordering::Relaxed)
            && (status.lock().unwrap().paused
                || (self.policy.idle
                    && self.activity.lock().unwrap().elapsed() < Duration::from_secs(5)))
        {
            if !paused {
                index.finish();
                status.lock().unwrap().waiting = true;
                paused = true;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if paused {
            status.lock().unwrap().waiting = false;
        }
    }
}
impl Default for Service {
    fn default() -> Self {
        Self {
            worker: Mutex::new(None),
            status: Shared::default(),
            activity: Arc::new(Mutex::new(Instant::now())),
        }
    }
}
pub(crate) struct Service {
    activity: Arc<Mutex<Instant>>,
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
        policy: Policy,
    ) -> Result<(), String> {
        let schedule = Schedule::new(policy, self.activity.clone())?;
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
            let index = Index::connect(&db, None, &schedule.policy).ok_or("Cannot open index.")?;
            for root in &forget {
                index.forget_root(root).map_err(|e| e.to_string())?;
            }
            index
                .prune(&forget, true, &schedule.excludes, &AtomicBool::new(false))
                .map_err(|e| e.to_string())?;
        }
        if watch.is_empty() && refresh.is_empty() {
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        status.lock().unwrap().running = true;
        let task = thread::spawn(move || {
            let result = maintain(&db, watch, refresh, &stop, &status, &schedule);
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
    (p.documents, p.bytes, p.entries, p.ready) =
        tauri::async_runtime::spawn_blocking(move || local::stats(&db))
            .await
            .map_err(|e| e.to_string())?;
    Ok(p)
}

#[tauri::command]
pub(crate) fn pause_indexing(service: tauri::State<Service>, paused: bool) {
    service.status.lock().unwrap().paused = paused;
}

#[tauri::command]
pub(crate) fn index_activity(service: tauri::State<Service>) {
    *service.activity.lock().unwrap() = Instant::now();
}

#[tauri::command]
pub(crate) async fn manage_index(
    app: tauri::AppHandle,
    watch: Vec<PathBuf>,
    refresh: Vec<PathBuf>,
    forget: Vec<PathBuf>,
    policy: Option<Policy>,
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
        app.state::<Service>().change(
            db,
            watch,
            refresh,
            forget,
            false,
            policy.unwrap_or_default(),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn clear_document_index(app: tauri::AppHandle) -> Result<(), String> {
    let db = database(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Service>()
            .change(db, vec![], vec![], vec![], true, Policy::default())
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

fn eligible(root: &Path, path: &Path) -> Option<std::fs::Metadata> {
    let rel = path.strip_prefix(root).ok()?;
    let mut dir = root.to_path_buf();
    let mut meta = dir.symlink_metadata().ok()?;
    if !meta.is_dir() || meta.is_symlink() {
        return None;
    }
    #[cfg(target_os = "linux")]
    use std::os::unix::fs::MetadataExt;
    #[cfg(target_os = "linux")]
    let device = meta.dev();
    for c in rel.components() {
        let std::path::Component::Normal(name) = c else {
            return None;
        };
        dir.push(name);
        meta = dir.symlink_metadata().ok()?;
        #[cfg(target_os = "linux")]
        if meta.dev() != device {
            return None;
        }
        if !allowed(root, &dir, &meta) {
            return None;
        }
    }
    meta.is_file().then_some(meta)
}

fn refresh_file(index: &Index, root: &Path, path: &Path, stop: &AtomicBool, status: &Shared) {
    let read = || -> Result<(), &'static str> {
        // A directory may have become a link since the filename sweep.
        let meta = eligible(root, path).ok_or("unreadable")?;
        // Any matching OCR language stamp is fresher than a plain refresh.
        let key = local::stamp(&meta, "").ok_or("unreadable")?;
        if index.current(path, &key).map_err(|_| "busy")? {
            return Ok(());
        }
        let (file, actual) = Document::open(path, &meta)?;
        if local::stamp(&actual, "").as_ref() != Some(&key) {
            return Err("changed");
        }
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .ok_or("invalid")?
            .to_ascii_lowercase();
        let doc = Document::read(&file, &actual, &ext, "", stop)?;
        if doc.locations.incomplete || doc.text.len() > 4 * 1024 * 1024 {
            return Err("incomplete");
        }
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
        Ok(())
    };
    let result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or(Err("unreadable"));
    if matches!(result,Err(e) if !matches!(e,"cancelled"|"changed"|"busy")) {
        let _ = index.remove(path);
    }
    let mut p = status.lock().unwrap();
    p.checked += 1;
    if result.is_err() {
        p.skipped += 1;
    }
}

const NO_ROOM: &str =
    "Filename index full. Increase the storage budget, exclude folders or rebuild this folder, then refresh.";
const TEXT_FULL: &str =
    "Document cache full. Filenames remain searchable. Use Hybrid to search all text or increase storage and refresh.";

fn catalog_error(e: rusqlite::Error) -> String {
    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
        NO_ROOM.into()
    } else {
        format!("Index update failed. {e}. Check storage and refresh.")
    }
}

fn sweep(
    db: &Path,
    roots: &[PathBuf],
    changes: Option<HashSet<PathBuf>>,
    stop: &AtomicBool,
    status: &Shared,
    schedule: &Schedule,
) -> Result<(), String> {
    let index = Index::connect(db, None, &schedule.policy).ok_or("Cannot open the local index.")?;
    // Keep just the bounded watcher batch or the completed folder IDs. A
    // full sweep streams paths out of the SQLite extension index below.
    let mut changed = Vec::new();
    let mut completed = Vec::new();
    if let Some(paths) = changes {
        for path in paths {
            schedule.yield_until_idle(&index, stop, status);
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let mut keep = None;
            let mut tracked = false;
            for root in roots.iter().filter(|r| path.starts_with(r)) {
                let Some(scope) = index.scope(root).map_err(catalog_error)? else {
                    continue;
                };
                tracked = true;
                if !schedule.excludes.excludes(&path, false) {
                    if let Some(meta) = eligible(root, &path) {
                        let depth = path.strip_prefix(root).unwrap().components().count();
                        index
                            .record(scope, &path, depth, &meta)
                            .map_err(catalog_error)?;
                        keep = Some(root);
                        continue;
                    }
                }
                index.remove_record(scope, &path).map_err(catalog_error)?;
            }
            status.lock().unwrap().files += 1;
            if let Some(root) = keep {
                if supported(&path, false) {
                    changed.push((root, path));
                }
            } else if tracked {
                index.remove(&path).map_err(catalog_error)?;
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
            schedule.yield_until_idle(&index, stop, status);
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // Reclaim stale cache entries before extending a nearly full
            // older database. Existing valid cached documents stay intact.
            index
                .prune(std::slice::from_ref(root), false, &schedule.excludes, stop)
                .map_err(catalog_error)?;
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let scope = index.begin_root(root).map_err(catalog_error)?;
            let mut walk = walkdir::WalkDir::new(root)
                .follow_links(false)
                .follow_root_links(false)
                .max_depth(1000)
                .into_iter();
            #[cfg(target_os = "linux")]
            use std::os::unix::fs::MetadataExt;
            #[cfg(target_os = "linux")]
            let device = root.metadata().ok().map(|m| m.dev());
            while let Some(item) = walk.next() {
                schedule.yield_until_idle(&index, stop, status);
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let Ok(item) = item else {
                    status.lock().unwrap().skipped += 1;
                    continue;
                };
                let path = item.path();
                let dir = item.file_type().is_dir();
                if schedule.excludes.excludes(path, dir)
                    || path == db
                    || (path.parent() == db.parent()
                        && path
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with(local::FILE)))
                {
                    if dir {
                        walk.skip_current_dir();
                    }
                    continue;
                }
                let Ok(meta) = item.metadata() else {
                    status.lock().unwrap().skipped += 1;
                    if dir {
                        walk.skip_current_dir();
                    }
                    continue;
                };
                #[cfg(target_os = "linux")]
                if dir && device.is_some_and(|dev| dev != meta.dev()) {
                    walk.skip_current_dir();
                    continue;
                }
                if !allowed(root, path, &meta) || path.to_str().is_none() {
                    if dir {
                        walk.skip_current_dir();
                    }
                    continue;
                }
                index
                    .record(scope, path, item.depth(), &meta)
                    .map_err(catalog_error)?;
                status.lock().unwrap().files += 1;
            }
            index.complete_root(scope, stop).map_err(catalog_error)?;
            completed.push((root, scope));
        }
    }

    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    if !index.writable() {
        return Err(if index.full.load(Ordering::Relaxed) {
            NO_ROOM
        } else {
            "Index busy. Try Refresh again."
        }
        .into());
    }
    index.start_documents().map_err(catalog_error)?;
    let previous = status.lock().unwrap().updated;
    let visit = |root: &Path, path: &Path| {
        schedule.yield_until_idle(&index, stop, status);
        if stop.load(Ordering::Relaxed) || !index.writable() {
            return false;
        }
        refresh_file(&index, root, path, stop, status);
        // Never count pending writes lost to a later SQLITE_FULL rollback.
        status.lock().unwrap().updated = previous + index.written();
        index.writable()
    };
    for (root, path) in changed {
        if !visit(root, &path) {
            break;
        }
    }
    'folders: for (root, scope) in completed {
        for ext in DOCUMENT_EXTENSIONS {
            let mut cursor = 0;
            loop {
                if stop.load(Ordering::Relaxed) || !index.writable() {
                    break 'folders;
                }
                let page = index
                    .document_page(scope, ext, cursor)
                    .map_err(catalog_error)?;
                if page.is_empty() {
                    break;
                }
                for (id, path) in page {
                    cursor = id;
                    if !visit(root, Path::new(&path)) {
                        break 'folders;
                    }
                }
            }
        }
    }
    index.finish();
    let mut p = status.lock().unwrap();
    p.updated = previous + index.written();
    if index.full.load(Ordering::Relaxed) {
        p.error = TEXT_FULL.into();
    } else if index.failed.load(Ordering::Relaxed) {
        p.error = "Document cache busy. Use Hybrid or refresh again.".into();
    }
    Ok(())
}

fn maintain(
    db: &Path,
    watch: Vec<PathBuf>,
    refresh: Vec<PathBuf>,
    stop: &AtomicBool,
    status: &Shared,
    schedule: &Schedule,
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
        if let Err(e) = sweep(db, &roots, None, stop, status, schedule) {
            // A failed refresh of one root must not stop other watches.
            status.lock().unwrap().error = e;
        }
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
            let directory_event = matches!(
                event.kind,
                notify::EventKind::Remove(notify::event::RemoveKind::Folder)
            );
            for path in event.paths {
                if full || changed.len() >= 1024 || directory_event || path.is_dir() {
                    full = true;
                } else {
                    changed.insert(path);
                }
            }
        }
        if !full && changed.is_empty() {
            continue;
        }
        status.lock().unwrap().running = true;
        let result = sweep(
            db,
            &watch,
            (!full).then_some(changed),
            stop,
            status,
            schedule,
        );
        let mut p = status.lock().unwrap();
        p.running = false;
        if let Err(e) = result {
            p.error = e;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn build_fixture(db: &Path, roots: &[PathBuf], policy: Policy) {
    let schedule = Schedule::new(policy, Service::default().activity).unwrap();
    sweep(
        db,
        roots,
        None,
        &AtomicBool::new(false),
        &Shared::default(),
        &schedule,
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn text_limit_preserves_names_existing_documents_and_incremental_updates() {
        let _guard = local::TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(local::FILE);
        let roots = ["Work", "More"].map(|s| dir.path().join(s));
        for root in &roots {
            fs::create_dir(root).unwrap();
        }
        // More than one page in the extension index. The subsequent Markdown
        // file is larger than the entire test database and forces SQLITE_FULL.
        for n in 0..260 {
            fs::write(roots[0].join(format!("file-{n}.TXT")), "small").unwrap();
        }
        let large = roots[0].join("large.md");
        fs::write(&large, "large ".repeat(180_000)).unwrap();
        fs::write(roots[1].join("additional.txt"), "second").unwrap();
        let stop = AtomicBool::new(false);
        let p = Shared::default();
        let mut schedule = Schedule::new(Policy::default(), Service::default().activity).unwrap();
        // After normal policy validation, use a tiny budget for the fixture.
        schedule.policy.storage_mib = 1;
        sweep(&db, &roots, None, &stop, &p, &schedule).unwrap();
        let (docs, bytes, entries, ready) = local::stats(&db);
        assert!(bytes <= 1024 * 1024);
        assert_eq!((docs, entries, ready.len()), (260, 264, 2));
        assert_eq!(p.lock().unwrap().error, TEXT_FULL);
        assert_eq!(p.lock().unwrap().updated, 260);

        let new_name = roots[1].join("fresh.bin");
        fs::write(&new_name, "more").unwrap();
        sweep(
            &db,
            &roots,
            Some(HashSet::from([large.clone(), new_name])),
            &stop,
            &p,
            &schedule,
        )
        .unwrap();
        assert_eq!(local::stats(&db).2, 265);
        let index = Index::connect(&db, None, &schedule.policy).unwrap();
        index.start_documents().unwrap();
        let mut doc = Document::empty();
        doc.text = "again ".repeat(180_000);
        index.store(&large, "oversized", &doc);
        assert!(index.full.load(Ordering::Relaxed));
        let first = roots[0].join("file-0.TXT");
        let stamp = local::stamp(&first.metadata().unwrap(), "").unwrap();
        assert!(matches!(
            index.lookup(&first, &stamp),
            local::Lookup::Found(_)
        ));
        drop(index);

        // A 1.7 sweep that stopped while adding text left ready=0. A later
        // refresh should finish that scope without re-extracting valid text.
        let old = Index::connect(&db, None, &schedule.policy).unwrap();
        old.begin_root(&roots[0]).unwrap();
        drop(old);
        assert_eq!(local::stats(&db).3.len(), 1);
        schedule.policy.storage_mib = 128;
        let recovered = Shared::default();
        sweep(&db, &roots, None, &stop, &recovered, &schedule).unwrap();
        assert!(recovered.lock().unwrap().error.is_empty());
        assert_eq!(local::stats(&db).0, 262);
        assert_eq!(local::stats(&db).3.len(), 2);
        assert_eq!(recovered.lock().unwrap().updated, 2);
    }

    #[test]
    fn partial_archive_keeps_the_filename_but_does_not_cache_incomplete_text() {
        use std::io::Write;
        let _guard = local::TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(local::FILE);
        let root = dir.path().join("docs");
        fs::create_dir(&root).unwrap();
        let mut zip = zip::ZipWriter::new(fs::File::create(root.join("partial.zip")).unwrap());
        for (name, body) in [("one.txt", "some text"), ("damaged.docx", "broken")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let p = Shared::default();
        let schedule = Schedule::new(Policy::default(), Service::default().activity).unwrap();
        sweep(&db, &[root], None, &AtomicBool::new(false), &p, &schedule).unwrap();
        assert_eq!(local::stats(&db).2, 2);
        assert_eq!(local::stats(&db).0, 0);
        assert_eq!(p.lock().unwrap().skipped, 1);
    }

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
        let policy = Schedule::new(Policy::default(), Service::default().activity).unwrap();
        sweep(&db, &roots, None, &stop, &p, &policy).unwrap();
        assert_eq!(local::stats(&db).0, 2);
        assert_eq!(p.lock().unwrap().updated, 2);
        fs::write(roots[0].join("a.txt"), "new words with new length").unwrap();
        sweep(&db, &roots, None, &stop, &p, &policy).unwrap();
        assert_eq!(p.lock().unwrap().updated, 3);
        let service = Service::default();
        service
            .change(
                db.clone(),
                vec![],
                vec![],
                vec![roots[0].clone()],
                false,
                Policy::default(),
            )
            .unwrap();
        assert_eq!(local::stats(&db).0, 1);
        fs::remove_file(roots[1].join("a.txt")).unwrap();
        sweep(&db, &roots[1..], None, &stop, &p, &policy).unwrap();
        assert_eq!(local::stats(&db).0, 0);
    }

    #[test]
    fn idle_wait_and_pause_release_cleanly_on_cancellation() {
        let _guard = local::TEST_INDEX.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        fs::create_dir(&root).unwrap();
        let db = dir.path().join(local::FILE);
        let service = Service::default();
        let policy = Policy {
            idle: true,
            ..Policy::default()
        };
        service
            .change(db.clone(), vec![], vec![root], vec![], false, policy)
            .unwrap();
        for _ in 0..50 {
            if service.status.lock().unwrap().waiting {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(service.status.lock().unwrap().waiting);
        service.status.lock().unwrap().paused = true;
        *service.activity.lock().unwrap() = Instant::now() - Duration::from_secs(6);
        thread::sleep(Duration::from_millis(200));
        assert!(service.status.lock().unwrap().waiting);
        service
            .change(db.clone(), vec![], vec![], vec![], false, Policy::default())
            .unwrap();
        assert!(local::stats(&db).3.is_empty());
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
            .change(
                db.clone(),
                vec![root.clone()],
                vec![],
                vec![],
                false,
                Policy::default(),
            )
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
        let binary = root.join("sample.bin");
        fs::write(&binary, "data").unwrap();
        wait(&|| local::stats(&db).2 == 2);
        let renamed = root.join("renamed.bin");
        fs::rename(&binary, &renamed).unwrap();
        fs::write(&renamed, "more data").unwrap();
        wait(&|| {
            rusqlite::Connection::open(&db)
                .unwrap()
                .query_row(
                    "SELECT size FROM files WHERE path=?",
                    [renamed.to_string_lossy()],
                    |r| r.get::<_, i64>(0),
                )
                .ok()
                == Some(9)
                && local::stats(&db).2 == 2
        });
        fs::remove_file(renamed).unwrap();
        wait(&|| local::stats(&db).2 == 1);
        service
            .change(db, vec![], vec![], vec![], false, Policy::default())
            .unwrap();
    }
}

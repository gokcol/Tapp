#[cfg(any(target_os = "macos", test))]
use std::io::{BufRead, BufReader};
#[cfg(windows)]
mod windows_index;
#[cfg(windows)]
use windows_index::index;
mod hybrid;
mod priority;
mod ranked;
use crate::matcher::{
    content::{DocumentScan, Matches},
    Matcher,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::Metadata,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Clone, Deserialize)]
pub struct Rule {
    pub field: String,
    pub op: String,
    pub value: String,
}
#[derive(Clone, Deserialize)]
pub struct Query {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub live_preview: bool,
    #[serde(default)]
    pub related: Option<FileEntry>,
    // An explicit empty selection should never turn into a filesystem walk.
    #[serde(default)]
    pub within: Option<Vec<String>>,
    #[serde(default)]
    pub local_index: bool,
    #[serde(default)]
    pub policy: crate::matcher::content::local::policy::Policy,
    #[serde(skip)]
    pub index_file: Option<PathBuf>,
    #[serde(default)]
    pub ocr_language: String,
    pub roots: Vec<String>,
    pub rules: Vec<Rule>,
    pub mode: String,
    pub any: bool,
    pub hidden: bool,
    pub packages: bool,
    pub case_sensitive: bool,
    pub max_depth: usize,
    #[serde(default = "default_limit")]
    pub result_limit: usize,
    #[serde(default)]
    pub include_trash: bool,
    #[serde(default)]
    pub calculate_folder_sizes: bool,
    #[serde(default = "default_diacritics")]
    pub diacritics_sensitive: bool,
    #[serde(default)]
    pub language: String,
}
const MAX_RESULTS: usize = 50_000;

impl Query {
    // The default safety ceiling and interactive previews must still stop
    // early. A smaller user-selected limit requests the best K over the scan.
    pub(crate) fn ranked_limit(&self) -> bool {
        !self.live_preview
            && self.result_limit < MAX_RESULTS
            && (self.related.is_some()
                || self
                    .rules
                    .iter()
                    .any(|r| matches!(r.op.as_str(), "smart" | "semantic")))
    }
}

fn default_limit() -> usize {
    MAX_RESULTS
}
fn default_diacritics() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FileEntry {
    #[serde(flatten, skip_deserializing)]
    pub matches: Option<Box<Matches>>,
    pub name: String,
    pub path: String,
    pub extension: String,
    pub kind: String,
    pub size: u64,
    pub modified: u64,
    pub created: Option<u64>,
    pub accessed: Option<u64>,
}
pub(crate) fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
#[cfg(test)]
pub fn validate(q: &Query) -> Result<Matcher, String> {
    prepare(q, &AtomicBool::new(false))
}
pub(crate) fn prepare(q: &Query, cancel: &AtomicBool) -> Result<Matcher, String> {
    if !matches!(q.model.as_str(), "" | "auto" | "compact" | "precision") {
        return Err("Choose an available offline model.".into());
    }
    if q.related.is_some()
        && (!q.rules.is_empty()
            || q.within.is_some()
            || q.calculate_folder_sizes
            || q.any
            || !matches!(q.mode.as_str(), "local" | "thorough"))
    {
        return Err("Choose a single source document and a direct or local search.".into());
    }
    if let Some(paths) = &q.within {
        if paths.len() > MAX_RESULTS
            || paths.iter().map(String::len).sum::<usize>() > 32 * 1024 * 1024
        {
            return Err("Narrow the result list before searching within it.".into());
        }
        if q.calculate_folder_sizes || !matches!(q.mode.as_str(), "thorough" | "local") {
            return Err(
                "Use a direct or local search without folder totals within results.".into(),
            );
        }
    }
    if q.roots.is_empty() {
        return Err("Choose at least one folder".into());
    }
    if !["hybrid", "fast", "thorough", "local"].contains(&q.mode.as_str()) {
        return Err("Invalid search mode".into());
    }
    for r in &q.roots {
        if !Path::new(r).is_absolute()
            || !Path::new(r).is_dir()
            || ((q.mode == "local" || q.within.is_some() || q.related.is_some())
                && Path::new(r).is_symlink())
        {
            return Err(format!("Folder is not available: {r}"));
        }
    }
    if !(1..=MAX_RESULTS).contains(&q.result_limit) || !(1..=1000).contains(&q.max_depth) {
        return Err(
            "Choose a result limit between 1 and 50,000 and a depth between 1 and 1,000.".into(),
        );
    }
    if q.calculate_folder_sizes && q.mode != "thorough" {
        return Err("Folder totals require a thorough scan.".into());
    }
    if !q.ocr_language.is_empty() && !crate::matcher::content::ocr::valid(&q.ocr_language) {
        return Err("Invalid OCR language.".into());
    }
    if q.mode == "local" && (!q.local_index || q.hidden || q.packages || q.include_trash) {
        return Err("Local mode requires indexed folders and visible files. Choose Hybrid for broader coverage.".into());
    }
    if q.mode == "local" {
        crate::matcher::content::local::catalog::check_ready(q, cancel)?;
    }
    let mut matcher = Matcher::compile(q)?;
    if let Some(seed) = &q.related {
        let path = Path::new(&seed.path);
        let meta = result_metadata(q, path, &matcher, &mut HashMap::new())
            .filter(|m| {
                m.is_file()
                    && m.len() == seed.size
                    && m.modified().map(millis).unwrap_or(0) == seed.modified
            })
            .ok_or(
                "The selected document changed or is outside the current folders. Search again.",
            )?;
        matcher.use_reference(q, path, &meta, cancel)?;
    }
    if matcher.has_content() && q.mode == "fast" {
        return Err("Choose Hybrid or Thorough for content search.".into());
    }
    Ok(matcher)
}

pub(crate) fn kind(m: &Metadata) -> &'static str {
    if m.is_symlink() {
        "symlink"
    } else if m.is_dir() {
        "folder"
    } else {
        "file"
    }
}

pub(crate) fn entry(p: &Path, m: &Metadata) -> FileEntry {
    let name = p
        .file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned();
    FileEntry {
        matches: None,
        name,
        path: p.to_string_lossy().into_owned(),
        extension: p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: kind(m).into(),
        size: m.len(),
        modified: m.modified().map(millis).unwrap_or(0),
        created: m.created().ok().map(millis),
        accessed: m.accessed().ok().map(millis),
    }
}

pub(crate) fn hidden_flag(_meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        _meta.file_attributes() & 0x2 != 0
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        _meta.st_flags() & 0x8000 != 0
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        false
    }
}

pub(crate) fn trash_dir(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    matches!(name.as_ref(), ".Trash" | ".Trashes")
        || name
            .strip_prefix(".Trash-")
            .is_some_and(|s| s.parse::<u32>().is_ok())
        || name.eq_ignore_ascii_case("$Recycle.Bin")
        || path.ends_with(".local/share/Trash")
}

pub(crate) fn package(path: &Path) -> bool {
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    ["app", "bundle", "framework"]
        .iter()
        .any(|kind| ext.eq_ignore_ascii_case(kind))
}

// Keep a whole-disk scan inside its requested volumes, without traversing
// system mirrors or virtual device trees. Explicitly chosen folders still work.
pub(crate) fn system_tree(root: &Path, path: &Path) -> bool {
    if root != Path::new("/") {
        return false;
    }
    if cfg!(target_os = "macos") {
        ["/System/Volumes", "/Volumes", "/dev", "/net"]
            .iter()
            .any(|dir| path.starts_with(dir))
    } else if cfg!(target_os = "linux") {
        ["/proc", "/sys", "/dev", "/run"]
            .iter()
            .any(|dir| path.starts_with(dir))
    } else {
        false
    }
}

fn excluded(path: &Path, meta: &std::fs::Metadata, q: &Query) -> bool {
    if meta.is_dir() && trash_dir(path) {
        return !q.include_trash;
    }
    if q.include_trash && meta.is_dir() && path.parent().is_some_and(trash_dir) {
        // The Recycle Bin's per-user directories may themselves be marked hidden.
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("S-1-"))
        {
            return false;
        }
    }
    let dot = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'));
    !q.hidden && (dot || hidden_flag(meta))
}

// Cache the visibility of the entire ancestor chain, not just the last
// folder. Reuse it for siblings and bound the paths retained in memory
// as the index moves to other directories.
const MAX_CACHED_DIRS: usize = 4096;

fn visible_parents(
    path: &Path,
    root: &Path,
    q: &Query,
    cache: &mut HashMap<PathBuf, bool>,
) -> bool {
    let mut missing = Vec::new();
    let mut visible = true;
    for parent in path.ancestors().skip(1).take_while(|p| *p != root) {
        if let Some(&cached) = cache.get(parent) {
            visible = cached;
            break;
        }
        missing.push(parent);
    }
    if cache.len() + missing.len() > MAX_CACHED_DIRS {
        cache.clear();
    }
    for parent in missing.into_iter().rev() {
        visible = visible
            && (q.packages || !package(parent))
            && parent
                .symlink_metadata()
                .is_ok_and(|meta| !meta.is_symlink() && !excluded(parent, &meta, q));
        cache.insert(parent.to_owned(), visible);
    }
    visible
}

fn indexed_entry(
    path: &Path,
    root: &Path,
    q: &Query,
    matcher: &Matcher,
    visible_dirs: &mut HashMap<PathBuf, bool>,
) -> Option<FileEntry> {
    if !matcher.could_match_path(path) {
        return None;
    }
    let rel = path.strip_prefix(root).ok()?;
    if rel.components().count() > q.max_depth || system_tree(root, path) {
        return None;
    }
    // An index can return descendants without ever returning their parents.
    if path != root && !visible_parents(path, root, q, visible_dirs) {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    if (path != root && excluded(path, &meta, q)) || !matcher.matches_after_path(path, &meta, None)
    {
        return None;
    }
    Some(entry(path, &meta))
}

// The providers write NUL-separated paths. Forward the complete paths in
// each available read together, without waiting for a full batch. An OS read
// can split a path in the middle of a UTF-8 character, so decode only later.
#[cfg(any(target_os = "macos", test))]
fn read_index(mut reader: impl BufRead, mut send: impl FnMut(Vec<u8>) -> bool) {
    let mut pending = Vec::new();
    while let Ok(bytes) = reader.fill_buf() {
        if bytes.is_empty() {
            return;
        }
        let end = bytes.iter().rposition(|&byte| byte == 0);
        let used = end.map_or(bytes.len(), |pos| pos + 1);
        pending.extend_from_slice(&bytes[..used]);
        reader.consume(used);
        if end.is_some() && !send(std::mem::take(&mut pending)) {
            break;
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn index(
    _: &str,
    _: Option<&str>,
    _: &AtomicBool,
    _: impl FnMut(&Path) -> bool,
) -> Result<(), String> {
    Err("Native index integration is unavailable on this platform. Use Thorough search.".into())
}

#[cfg(target_os = "macos")]
fn index(
    root: &str,
    term: Option<&str>,
    cancel: &AtomicBool,
    mut visit: impl FnMut(&Path) -> bool,
) -> Result<(), String> {
    #[cfg(test)]
    if root.ends_with("tapp-test-slow-index") {
        std::thread::sleep(Duration::from_millis(250));
        return Ok(());
    }
    use std::process::{Command, Stdio};
    let mut command = Command::new("/usr/bin/mdfind");
    let query = term.map_or_else(
        || "kMDItemFSName == '*'".to_owned(),
        |word| format!("kMDItemTextContent == '*{word}*'cd"),
    );
    command.args(["-0", "-onlyin", root, &query]);
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    std::thread::spawn(move || {
        read_index(BufReader::with_capacity(32 * 1024, stdout), |block| {
            tx.send(block).is_ok()
        });
    });
    let start = Instant::now();
    let mut interrupted = false;
    let mut capped = false;
    let stop = || cancel.load(Ordering::Relaxed) || start.elapsed() >= Duration::from_secs(30);
    'drain: loop {
        if stop() {
            interrupted = true;
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(block) => {
                for bytes in block.split(|&byte| byte == 0).filter(|p| !p.is_empty()) {
                    let Ok(text) = std::str::from_utf8(bytes) else {
                        continue;
                    };
                    let path = Path::new(text);
                    if stop() {
                        interrupted = true;
                        let _ = child.kill();
                        break 'drain;
                    }
                    if path.starts_with(root) && !visit(path) {
                        capped = true;
                        let _ = child.kill();
                        break 'drain;
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    drop(rx);
    let status = child.wait().map_err(|e| e.to_string())?;
    if capped || cancel.load(Ordering::Relaxed) {
        Ok(())
    } else if interrupted {
        Err("Index query stopped or exceeded 30 seconds.".into())
    } else if !status.success() {
        Err("The operating system index is unavailable.".into())
    } else {
        Ok(())
    }
}

struct FolderTotal {
    depth: usize,
    path: PathBuf,
    meta: Metadata,
    bytes: u64,
}

// Accumulate totals only for the active ancestor chain. Closing a directory
// emits its final size once. Never rescan a subtree for each possible match.
fn finish_folders(
    stack: &mut Vec<FolderTotal>,
    depth: usize,
    documents: &mut DocumentScan,
    visit: &mut impl FnMut(Option<FileEntry>, &'static str) -> bool,
) -> bool {
    while stack.last().is_some_and(|folder| folder.depth >= depth) {
        let folder = stack.pop().unwrap();
        if let Some(parent) = stack.last_mut() {
            parent.bytes = parent.bytes.saturating_add(folder.bytes);
        }
        if !documents.visit(&folder.path, &folder.meta, Some(folder.bytes), false, visit) {
            return false;
        }
    }
    true
}

fn scan(
    root: &Path,
    q: &Query,
    documents: &mut DocumentScan,
    mut names: Option<hybrid::Names>,
    cancel: &AtomicBool,
    skipped: &mut usize,
    visit: &mut impl FnMut(Option<FileEntry>, &'static str) -> bool,
) -> bool {
    let mut stack = Vec::new();
    #[cfg(target_os = "linux")]
    use std::os::unix::fs::MetadataExt;
    #[cfg(target_os = "linux")]
    let root_device = root.metadata().ok().map(|m| m.dev());
    let mut walk = walkdir::WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
        .max_depth(q.max_depth)
        .into_iter();
    let mut hints = priority::Hints::start(root, q);
    let mut prioritized = HashSet::new();
    while let Some(item) = walk.next() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if let Some(h) = names.as_mut() {
            match h.next(root, q, documents.matcher) {
                Ok(Some(hit)) => {
                    if !visit(Some(hit), "index") {
                        return false;
                    }
                }
                Err(()) => names = None,
                Ok(None) => (),
            }
        }
        if let Some(h) = hints.as_mut() {
            match h.next(root, q, documents) {
                Ok(Some((path, meta))) => {
                    if !prioritized.contains(&path) {
                        if !documents.visit(&path, &meta, None, true, visit) {
                            return false;
                        }
                        prioritized.insert(path);
                    }
                }
                Err(()) => hints = None,
                Ok(None) => (),
            }
        }
        let Ok(item) = item else {
            *skipped += 1;
            continue;
        };
        let depth = item.depth();
        if !finish_folders(&mut stack, depth, documents, visit) {
            return false;
        }
        let path = item.path();
        let is_dir = item.file_type().is_dir();
        // A directory with a non-matching name can still contain hits. Totals
        // also need every included file, even ones the search will reject.
        let prefilter = !is_dir && !q.calculate_folder_sizes;
        if prefilter && !documents.matcher.could_match_path(path) {
            if !visit(None, "filesystem") {
                return false;
            }
            continue;
        }
        let Ok(meta) = item.metadata() else {
            *skipped += 1;
            if is_dir {
                walk.skip_current_dir();
            }
            continue;
        };
        // Do the device check here. A WalkDir configured to skip mounts can
        // yield a mount without pushing it, making skip_current_dir pop its parent.
        #[cfg(target_os = "linux")]
        if is_dir && root_device.is_some_and(|dev| dev != meta.dev()) {
            walk.skip_current_dir();
            continue;
        }
        // The desktop trash lives below a hidden directory. Pass through only
        // these two ancestors without exposing unrelated .local data.
        if q.include_trash && !q.hidden && depth > 0 {
            if is_dir && (path.ends_with(".local") || (depth > 1 && path.ends_with(".local/share")))
            {
                continue;
            }
            if path.parent().is_some_and(|p| {
                (depth > 1 && p.ends_with(".local"))
                    || (depth > 2 && p.ends_with(".local/share") && !trash_dir(path))
            }) {
                if is_dir {
                    walk.skip_current_dir();
                }
                continue;
            }
        }
        if depth != 0 && (system_tree(root, path) || excluded(path, &meta, q)) {
            if is_dir {
                walk.skip_current_dir();
            }
            continue;
        }
        if is_dir && depth > 0 && !q.packages && package(path) {
            walk.skip_current_dir();
        }
        if q.calculate_folder_sizes && is_dir {
            stack.push(FolderTotal {
                depth,
                path: item.into_path(),
                meta,
                bytes: 0,
            });
            continue;
        }
        if meta.is_file() {
            if let Some(parent) = stack.last_mut() {
                parent.bytes = parent.bytes.saturating_add(meta.len());
            }
        }
        if let Some(h) = hints.as_mut() {
            h.remember(path);
        }
        if let Some(h) = names.as_mut() {
            h.remember(path);
        }
        if !prioritized.is_empty() && prioritized.remove(path) {
            continue;
        }
        if !documents.visit(path, &meta, None, prefilter, visit) {
            return false;
        }
    }
    !cancel.load(Ordering::Relaxed)
        && documents.flush(visit)
        && finish_folders(&mut stack, 0, documents, visit)
}

// Tauri serializes events synchronously. Borrow the worker's batch until
// emit returns, avoiding a second copy of all strings in a JSON value tree.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SearchEvent<'a> {
    Batch {
        rows: &'a [FileEntry],
        #[serde(skip_serializing_if = "Option::is_none")]
        provisional: Option<Vec<&'a FileEntry>>,
        scanned: usize,
        source: &'static str,
    },
    Done {
        scanned: usize,
        skipped: usize,
        count: usize,
        cancelled: bool,
        limited: bool,
        seconds: f64,
        reused: usize,
        warnings: Vec<String>,
    },
}

const FIRST_BATCH: usize = 100;
const MAX_BATCH: usize = 512;

fn overlapping_roots(roots: &[String]) -> bool {
    if roots.len() < 2 {
        return false;
    }
    // Path ordering groups a parent with all its descendants, including
    // on Windows. Test components, so /images2 isn't inside /images.
    let mut paths: Vec<_> = roots.iter().map(Path::new).collect();
    paths.sort_unstable();
    paths.windows(2).any(|pair| pair[1].starts_with(pair[0]))
}

// Recheck the original scope and visibility before reopening a displayed path.
// Folder hits are candidates themselves, never new roots for a directory walk.
pub(crate) fn result_metadata(
    q: &Query,
    path: &Path,
    matcher: &Matcher,
    cache: &mut HashMap<PathBuf, bool>,
) -> Option<Metadata> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return None;
    }
    let root = q
        .roots
        .iter()
        .map(Path::new)
        .filter(|p| path.starts_with(p))
        .max_by_key(|p| p.as_os_str().len())?;
    if path.strip_prefix(root).ok()?.components().count() > q.max_depth
        || system_tree(root, path)
        || (path != root && !visible_parents(path, root, q, cache))
    {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    if path != root && excluded(path, &meta, q)
        || (q.mode == "local"
            && (meta.is_symlink() || matcher.excluded_from_index(path, meta.is_dir())))
    {
        return None;
    }
    Some(meta)
}

pub(crate) fn match_page(
    mut q: Query,
    file: &FileEntry,
    offset: usize,
    cancel: &AtomicBool,
) -> Result<Box<Matches>, String> {
    const STALE: &str = "This file or its matches changed. Run the search again.";
    q.result_limit = 1;
    if q.roots.iter().any(|r| Path::new(r).is_symlink()) {
        return Err(STALE.into());
    }
    let matcher = prepare(&q, cancel)?;
    let path = Path::new(&file.path);
    let meta = result_metadata(&q, path, &matcher, &mut HashMap::new()).ok_or(STALE)?;
    if !meta.is_file()
        || meta.len() != file.size
        || meta.modified().map(millis).unwrap_or(0) != file.modified
    {
        return Err(STALE.into());
    }
    let mut scan = DocumentScan::new(&matcher, cancel, false, &q);
    scan.match_page(path, &meta, offset)
        .ok_or_else(|| STALE.into())
}

pub fn run(
    q: Query,
    matcher: Matcher,
    cancel: Arc<AtomicBool>,
    mut emit: impl FnMut(SearchEvent<'_>),
) {
    let overlaps = overlapping_roots(&q.roots);
    let is_ranked = q.ranked_limit();
    let mut ranked = is_ranked.then(|| ranked::TopK::new(q.result_limit));
    // A ranking scan can cover millions of matches. Its heap deduplicates
    // retained rows, so never retain every processed document path as well.
    let track_documents = overlaps && ranked.is_none();
    let mut seen = HashSet::<Box<str>>::new();
    let mut batch = Vec::with_capacity(FIRST_BATCH);
    let mut scanned = 0usize;
    let mut skipped = 0usize;
    let mut count = 0usize;
    let start = Instant::now();
    let mut tick = start;
    let mut warnings = Vec::new();
    if matcher.keyword_fallback() {
        warnings.push(
            if q.related.is_some() {
                "Using text similarity only."
            } else if q.live_preview {
                "Keyword preview."
            } else {
                "Using multilingual keywords only. Add a model in Index & OCR for meaning."
            }
            .into(),
        );
    }
    let mut reused = 0;
    {
        let mut threshold = 1;
        let mut last_preview = start;
        let mut visit = |file: Option<FileEntry>, source: &'static str| {
            scanned += 1;
            let first_ranked = ranked.is_some() && count == 0 && file.is_some();
            if let Some(file) = file {
                // A walk visits each path once. Retain only paths that could
                // be encountered again in a second root or another provider.
                // Distinct non-UTF-8 paths may share the same display string.
                let remember = source == "index" || overlaps || file.path.contains('\u{fffd}');
                if let Some(top) = &mut ranked {
                    top.push(file, remember);
                    count = top.len();
                } else if seen.is_empty() || !seen.contains(file.path.as_str()) {
                    if remember {
                        seen.insert(file.path.as_str().into());
                    }
                    batch.push(file);
                    count += 1;
                }
            }
            if first_ranked
                || batch.len() >= threshold
                || tick.elapsed() >= Duration::from_millis(100)
            {
                let provisional = if is_ranked
                    && (first_ranked || last_preview.elapsed() >= Duration::from_millis(400))
                {
                    last_preview = Instant::now();
                    ranked.as_mut().and_then(ranked::TopK::preview)
                } else {
                    None
                };
                emit(SearchEvent::Batch {
                    rows: &batch,
                    scanned,
                    source: if is_ranked { "ranking matches" } else { source },
                    provisional,
                });
                if !batch.is_empty() {
                    threshold = MAX_BATCH;
                }
                batch.clear();
                tick = Instant::now();
            }
            if ranked.is_some() {
                !cancel.load(Ordering::Relaxed)
            } else {
                count < q.result_limit
            }
        };
        let mut more = true;
        if let Some(paths) = &q.within {
            let mut documents = DocumentScan::new(&matcher, &cancel, false, &q);
            let mut dirs = HashMap::new();
            let mut checked = HashSet::new();
            let mut emit_subset = |file, _source: &'static str| visit(file, "previous results");
            for name in paths {
                if cancel.load(Ordering::Relaxed) || !more {
                    break;
                }
                let path = Path::new(name);
                if !checked.insert(path) {
                    continue;
                }
                if !matcher.could_match_path(path) {
                    more = emit_subset(None, "previous results");
                    continue;
                }
                let Some(meta) = result_metadata(&q, path, &matcher, &mut dirs) else {
                    skipped += 1;
                    continue;
                };
                more = documents.visit(path, &meta, None, true, &mut emit_subset);
            }
            if more && !cancel.load(Ordering::Relaxed) {
                documents.flush(&mut emit_subset);
            }
            reused = documents.finish(&mut warnings);
            warnings.extend(documents.warnings());
            more = false;
        } else if q.mode == "local" {
            let mut documents = DocumentScan::new(&matcher, &cancel, track_documents, &q);
            let mut visible = HashMap::new();
            let mut previous = None::<PathBuf>;
            let mut emit_local = |row, _source: &'static str| visit(row, "local index");
            let result = crate::matcher::content::local::catalog::read(&q, &cancel, |root, p| {
                if previous.as_deref() != Some(root) {
                    visible.clear();
                    previous = Some(root.to_owned());
                }
                if !matcher.could_match_path(p)
                    || p.strip_prefix(root).map_or(true, |rel| {
                        rel.components()
                            .any(|c| c == std::path::Component::ParentDir)
                    })
                    || system_tree(root, p)
                    || (p != root && !visible_parents(p, root, &q, &mut visible))
                {
                    return emit_local(None, "local index");
                }
                let Ok(meta) = p.symlink_metadata() else {
                    return emit_local(None, "local index");
                };
                if meta.is_symlink()
                    || (p != root && excluded(p, &meta, &q))
                    || matcher.excluded_from_index(p, meta.is_dir())
                {
                    return emit_local(None, "local index");
                }
                documents.visit(p, &meta, None, true, &mut emit_local)
            });
            if let Err(e) = result {
                warnings.push(e);
            }
            if !cancel.load(Ordering::Relaxed) {
                documents.flush(&mut emit_local);
            }
            reused = documents.finish(&mut warnings);
            warnings.extend(documents.warnings());
        }
        if q.mode == "fast" {
            for root in &q.roots {
                if !more || cancel.load(Ordering::Relaxed) {
                    break;
                }
                let path = Path::new(root);
                let mut visible_dirs = HashMap::new();
                if let Err(e) = index(root, None, &cancel, |p| {
                    let row = indexed_entry(p, path, &q, &matcher, &mut visible_dirs);
                    more = visit(row, "index");
                    more
                }) {
                    warnings.push(e);
                }
            }
        }
        if !matches!(q.mode.as_str(), "fast" | "local") && more {
            let matcher = Arc::new(matcher);
            let mut documents = DocumentScan::new(&matcher, &cancel, track_documents, &q);
            for root in &q.roots {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if !scan(
                    Path::new(root),
                    &q,
                    &mut documents,
                    hybrid::Names::start(root, &q, &matcher),
                    &cancel,
                    &mut skipped,
                    &mut visit,
                ) {
                    break;
                }
            }
            reused = documents.finish(&mut warnings);
            warnings.extend(documents.warnings());
        }
    }
    // On cancellation, publish the best matches from the completed work too.
    let limited = if let Some(top) = ranked {
        let limited = top.truncated();
        for row in top.sorted() {
            batch.push(row);
            if batch.len() == MAX_BATCH {
                emit(SearchEvent::Batch {
                    rows: &batch,
                    provisional: None,
                    scanned,
                    source: "finished",
                });
                batch.clear();
            }
        }
        limited
    } else {
        count >= q.result_limit
    };
    if !batch.is_empty() {
        emit(SearchEvent::Batch {
            rows: &batch,
            provisional: None,
            scanned,
            source: "finished",
        });
    }
    emit(SearchEvent::Done {
        scanned,
        skipped,
        count,
        cancelled: cancel.load(Ordering::Relaxed),
        limited,
        reused,
        seconds: start.elapsed().as_secs_f64(),
        warnings,
    });
}
#[cfg(test)]
mod tests {
    mod advanced;
    mod catalog;
    mod documents;
    mod hybrid;
    mod preview_benchmark;
    use super::*;
    pub(super) fn query(root: String) -> Query {
        Query {
            live_preview: false,
            within: None,
            related: None,
            model: String::new(),
            roots: vec![root],
            local_index: false,
            policy: Default::default(),
            index_file: None,
            ocr_language: String::new(),
            rules: vec![],
            mode: "thorough".into(),
            any: false,
            hidden: false,
            packages: false,
            case_sensitive: false,
            max_depth: 100,
            diacritics_sensitive: true,
            language: "en".into(),
            include_trash: false,
            calculate_folder_sizes: false,
            result_limit: MAX_RESULTS,
        }
    }
    fn run(q: Query, cancel: Arc<AtomicBool>, mut emit: impl FnMut(serde_json::Value)) {
        let matcher = validate(&q).unwrap();
        super::run(q, matcher, cancel, |event| {
            emit(serde_json::to_value(event).unwrap())
        });
    }
    fn matches(f: &FileEntry, rule: &Rule, case: bool) -> bool {
        let mut q = query(String::new());
        q.rules.push(rule.clone());
        q.case_sensitive = case;
        Matcher::compile(&q).unwrap().matches(f)
    }
    pub(super) fn collect(q: Query) -> (Vec<serde_json::Value>, serde_json::Value) {
        let mut rows = Vec::new();
        let mut done = serde_json::Value::Null;
        run(q, Arc::new(AtomicBool::new(false)), |event| {
            if event["type"] == "batch" {
                rows.extend(event["rows"].as_array().unwrap().clone());
            } else {
                done = event;
            }
        });
        (rows, done)
    }

    #[test]
    #[ignore = "creates and removes 50,000 temporary files for a release-mode benchmark"]
    fn benchmark_search() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..200 {
            let folder = d.path().join(format!("Test Project {i:04}"));
            std::fs::create_dir(&folder).unwrap();
            for j in 0..250 {
                let ext = if j % 50 == 0 { "PDF" } else { "txt" };
                std::fs::File::create(folder.join(format!("Annual Report {i:04}-{j:04}.{ext}")))
                    .unwrap();
            }
        }
        let mut q = query(d.path().to_string_lossy().into());
        for (field, op, value, expected) in [
            ("name", "contains", "XYZ-no-hit", 0),
            ("extension", "equals", "pdf", 1000),
            ("kind", "equals", "folder", 201),
            ("all", "", "", MAX_RESULTS),
        ] {
            q.rules.clear();
            if field != "all" {
                q.rules.push(Rule {
                    field: field.into(),
                    op: op.into(),
                    value: value.into(),
                });
            }
            q.calculate_folder_sizes = field == "kind";
            let mut times = [Duration::ZERO; 5];
            for elapsed in &mut times {
                let mut total = 0;
                let mut finished = false;
                let start = Instant::now();
                super::run(
                    q.clone(),
                    validate(&q).unwrap(),
                    Arc::new(AtomicBool::new(false)),
                    |event| {
                        match &event {
                            SearchEvent::Batch { rows, .. } => total += rows.len(),
                            SearchEvent::Done { count, skipped, .. } => {
                                assert_eq!(*count, expected);
                                assert_eq!(*skipped, 0);
                                finished = true;
                            }
                        }
                        std::hint::black_box(serde_json::to_vec(&event).unwrap());
                    },
                );
                *elapsed = start.elapsed();
                assert!(finished);
                assert_eq!(total, expected);
            }
            times.sort_unstable();
            println!("{field} ({expected} results) median {:?}", times[2]);
        }
    }

    #[test]
    fn folder_totals_obey_scan_options_before_filtering() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        std::fs::create_dir_all(root.join("child/nested")).unwrap();
        std::fs::create_dir_all(root.join("Tools.app")).unwrap();
        std::fs::write(root.join("child/nested/deep"), "abc").unwrap();
        std::fs::write(root.join("child/visible"), "hello").unwrap();
        std::fs::write(root.join("Tools.app/data"), "1234567").unwrap();
        std::fs::write(root.join(".hidden"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root, root.join("loop")).unwrap();
        let mut q = query(root.to_string_lossy().into());
        q.calculate_folder_sizes = true;
        q.rules.push(Rule {
            field: "kind".into(),
            op: "equals".into(),
            value: "folder".into(),
        });
        let (rows, _) = collect(q.clone());
        assert_eq!(rows.last().unwrap()["size"], 8);
        assert_eq!(
            rows.iter().find(|r| r["name"] == "nested").unwrap()["size"],
            3
        );
        q.max_depth = 2;
        q.packages = true;
        q.hidden = true;
        q.rules.push(Rule {
            field: "size".into(),
            op: "greater".into(),
            value: "9".into(),
        });
        let (rows, _) = collect(q);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["size"], 13);
    }

    #[test]
    fn trash_is_independent_of_hidden_items() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        for folder in [
            ".Trash",
            "$Recycle.Bin",
            ".local/share/Trash/files",
            ".local/share/elsewhere",
        ] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("example.txt"), "hi").unwrap();
        }
        let mut q = query(root.to_string_lossy().into());
        q.rules.push(Rule {
            field: "extension".into(),
            op: "equals".into(),
            value: "txt".into(),
        });
        assert!(collect(q.clone()).0.is_empty());
        q.include_trash = true;
        assert_eq!(collect(q.clone()).0.len(), 3);
        q.include_trash = false;
        q.hidden = true;
        assert_eq!(collect(q).0.len(), 1);
    }

    #[test]
    fn limits_stop_the_walk_and_reject_invalid_values() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..10 {
            std::fs::write(d.path().join(i.to_string()), "").unwrap();
        }
        let mut q = query(d.path().to_string_lossy().into());
        for invalid in [0, MAX_RESULTS + 1] {
            q.result_limit = invalid;
            assert!(validate(&q).is_err());
        }
        q.result_limit = 3;
        let (rows, done) = collect(q);
        assert_eq!(rows.len(), 3);
        assert_eq!(done["scanned"], 3);
        assert_eq!(done["limited"], true);
        assert_eq!(done["cancelled"], false);
    }

    #[test]
    fn index_blocks_end_on_complete_paths_and_stop_on_receiver_close() {
        let data = "/test/é.pdf\0/test/İstanbul\nreport.txt\0/test/日\0";
        for capacity in 1..=data.len() {
            let reader = BufReader::with_capacity(capacity, data.as_bytes());
            let mut output = Vec::new();
            read_index(reader, |block| {
                assert!(block.ends_with(&[0]));
                assert!(std::str::from_utf8(&block).is_ok());
                output.extend_from_slice(&block);
                true
            });
            assert_eq!(output, data.as_bytes());
        }
        let mut blocks = 0;
        read_index(BufReader::with_capacity(2, data.as_bytes()), |_| {
            blocks += 1;
            false
        });
        assert_eq!(blocks, 1);
    }

    #[test]
    fn cached_parent_visibility_preserves_exclusions_and_skips_unmatched_paths() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut q = query(root.to_string_lossy().into());
        q.rules.push(Rule {
            field: "extension".into(),
            op: "equals".into(),
            value: "pdf".into(),
        });
        let matcher = validate(&q).unwrap();
        let mut cache = HashMap::new();
        for folder in [".hidden/sub", "visible/sub"] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let len = cache.len();
            assert!(
                indexed_entry(&dir.join("ignored.txt"), root, &q, &matcher, &mut cache).is_none()
            );
            assert_eq!(len, cache.len());
            for name in ["a.pdf", "b.PDF"] {
                let path = dir.join(name);
                std::fs::write(&path, "ok").unwrap();
                assert_eq!(
                    indexed_entry(&path, root, &q, &matcher, &mut cache).is_some(),
                    folder == "visible/sub"
                );
            }
        }
    }

    #[test]
    fn streamed_batches_are_bounded_and_deliver_the_last_partial_batch_once() {
        let d = tempfile::tempdir().unwrap();
        let total = FIRST_BATCH + MAX_BATCH + 17;
        for i in 0..total {
            std::fs::write(d.path().join(i.to_string()), "").unwrap();
        }
        let q = query(d.path().to_string_lossy().into());
        let mut paths = HashSet::new();
        let mut finished = false;
        super::run(
            q.clone(),
            validate(&q).unwrap(),
            Arc::new(AtomicBool::new(false)),
            |event| {
                assert!(!finished);
                match event {
                    SearchEvent::Batch { rows, .. } => {
                        if paths.is_empty() {
                            assert!(rows.len() <= 1);
                        }
                        assert!(rows.len() <= MAX_BATCH);
                        for row in rows {
                            assert!(paths.insert(row.path.clone()));
                        }
                    }
                    SearchEvent::Done { count, .. } => {
                        assert_eq!(count, total + 1); // Include the root itself.
                        assert_eq!(count, paths.len());
                        finished = true;
                    }
                }
            },
        );
        assert!(finished);
    }

    #[test]
    fn indexed_results_obey_ancestor_and_depth_checks() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let item = root.join(".hidden").join("Tool.app").join("Test.PDF");
        std::fs::create_dir_all(item.parent().unwrap()).unwrap();
        std::fs::write(&item, "abc").unwrap();
        let mut q = query(root.to_string_lossy().into());
        let find = |q: &Query| {
            indexed_entry(
                &item,
                root,
                q,
                &validate(q).unwrap(),
                &mut Default::default(),
            )
        };
        assert!(find(&q).is_none());
        q.packages = true;
        assert!(find(&q).is_none());
        q.hidden = true;
        assert_eq!(find(&q).unwrap().extension, "PDF");
        q.max_depth = 2;
        assert!(find(&q).is_none());
    }
    #[test]
    fn scan_filters_and_hides() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Report.PDF"), "abc").unwrap();
        std::fs::write(d.path().join(".secret.pdf"), "").unwrap();
        let mut q = query(d.path().to_string_lossy().into());
        q.rules.push(Rule {
            field: "extension".into(),
            op: "equals".into(),
            value: "pdf".into(),
        });
        let mut rows = vec![];
        run(q, Arc::new(AtomicBool::new(false)), |v| {
            if v["type"] == "batch" {
                rows.extend(v["rows"].as_array().unwrap().clone());
            }
        });
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "Report.PDF");
    }
    #[test]
    fn invalid_regex_rejected() {
        let mut q = query(std::env::temp_dir().to_string_lossy().into());
        q.rules.push(Rule {
            field: "name".into(),
            op: "regex".into(),
            value: "[".into(),
        });
        assert!(validate(&q).is_err());
    }
    #[test]
    fn cancellation_finishes() {
        let q = query(std::env::temp_dir().to_string_lossy().into());
        let mut done = false;
        run(q, Arc::new(AtomicBool::new(true)), |v| {
            if v["type"] == "done" {
                done = v["cancelled"].as_bool().unwrap();
            }
        });
        assert!(done);
    }
    #[test]
    fn disjoint_search_roots_do_not_need_per_hit_storage() {
        let mut roots = vec!["photos".into(), "photos-2026".into(), "photos2".into()];
        assert!(!overlapping_roots(&roots));
        roots.insert(0, "photos/summer".into());
        assert!(overlapping_roots(&roots));
        assert!(overlapping_roots(&["docs".into(), "docs".into()]));
    }

    #[test]
    fn overlapping_roots_are_deduplicated() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("child")).unwrap();
        std::fs::write(d.path().join("child/a.txt"), "hello").unwrap();
        let mut q = query(d.path().to_string_lossy().into());
        q.roots
            .push(d.path().join("child").to_string_lossy().into());
        q.rules = vec![Rule {
            field: "kind".into(),
            op: "equals".into(),
            value: "file".into(),
        }];
        let mut total = 0;
        run(q, Arc::new(AtomicBool::new(false)), |v| {
            if v["type"] == "done" {
                total = v["count"].as_u64().unwrap();
            }
        });
        assert_eq!(total, 1);
    }
    #[test]
    fn wildcard_size_and_unknown_dates() {
        let f = FileEntry {
            matches: None,
            name: "Report.PDF".into(),
            path: "/Report.PDF".into(),
            extension: "pdf".into(),
            kind: "file".into(),
            size: 2000,
            modified: 1000,
            created: None,
            accessed: None,
        };
        assert!(matches(
            &f,
            &Rule {
                field: "name".into(),
                op: "glob".into(),
                value: "*.pdf".into()
            },
            false
        ));
        assert!(!matches(
            &f,
            &Rule {
                field: "name".into(),
                op: "glob".into(),
                value: "*.pdf".into()
            },
            true
        ));
        assert!(matches(
            &f,
            &Rule {
                field: "size".into(),
                op: "greater".into(),
                value: "1000".into()
            },
            false
        ));
        assert!(!matches(
            &f,
            &Rule {
                field: "created".into(),
                op: "before".into(),
                value: "2000".into()
            },
            false
        ));
    }
}

use crate::matcher::Matcher;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
fn default_limit() -> usize {
    MAX_RESULTS
}
fn default_diacritics() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub extension: String,
    pub kind: String,
    pub size: u64,
    pub modified: u64,
    pub created: Option<u64>,
    pub accessed: Option<u64>,
}
fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
pub fn validate(q: &Query) -> Result<Matcher, String> {
    if q.roots.is_empty() {
        return Err("Choose at least one folder".into());
    }
    if !["hybrid", "fast", "thorough"].contains(&q.mode.as_str()) {
        return Err("Invalid search mode".into());
    }
    for r in &q.roots {
        if !Path::new(r).is_absolute() || !Path::new(r).is_dir() {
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
    Matcher::compile(q)
}

fn entry(p: &Path, m: &std::fs::Metadata) -> FileEntry {
    let name = p
        .file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned();
    FileEntry {
        name,
        path: p.to_string_lossy().into_owned(),
        extension: p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        kind: if m.is_symlink() {
            "symlink"
        } else if m.is_dir() {
            "folder"
        } else {
            "file"
        }
        .into(),
        size: m.len(),
        modified: m.modified().map(millis).unwrap_or(0),
        created: m.created().ok().map(millis),
        accessed: m.accessed().ok().map(millis),
    }
}

fn hidden_flag(_meta: &std::fs::Metadata) -> bool {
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

fn trash_dir(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    matches!(name.as_ref(), ".Trash" | ".Trashes")
        || name
            .strip_prefix(".Trash-")
            .is_some_and(|s| s.parse::<u32>().is_ok())
        || name.eq_ignore_ascii_case("$Recycle.Bin")
        || path.ends_with(".local/share/Trash")
}

fn package(path: &Path) -> bool {
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    ["app", "bundle", "framework"]
        .iter()
        .any(|kind| ext.eq_ignore_ascii_case(kind))
}

// Keep a whole-disk scan inside its requested volumes, without traversing
// system mirrors or virtual device trees. Explicitly chosen folders still work.
fn system_tree(root: &Path, path: &Path) -> bool {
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

fn indexed_entry(
    path: &Path,
    root: &Path,
    q: &Query,
    excluded_dirs: &mut std::collections::HashMap<PathBuf, bool>,
) -> Option<FileEntry> {
    let rel = path.strip_prefix(root).ok()?;
    if rel.components().count() > q.max_depth || system_tree(root, path) {
        return None;
    }
    // An index can return descendants without ever returning their parents.
    if path != root {
        for parent in path.ancestors().skip(1).take_while(|p| *p != root) {
            if let Some(&skip) = excluded_dirs.get(parent) {
                if skip {
                    return None;
                }
                continue;
            }
            let meta = parent.symlink_metadata().ok()?;
            let skip =
                meta.is_symlink() || excluded(parent, &meta, q) || (!q.packages && package(parent));
            if excluded_dirs.len() < MAX_RESULTS {
                excluded_dirs.insert(parent.to_owned(), skip);
            }
            if skip {
                return None;
            }
        }
    }
    let meta = path.symlink_metadata().ok()?;
    if path != root && excluded(path, &meta, q) {
        return None;
    }
    Some(entry(path, &meta))
}

// Index providers use documented OS query tools. Requests are passed as arguments or
// environment values; user input is never interpolated into shell source.
fn index(
    root: &str,
    cancel: &AtomicBool,
    mut visit: impl FnMut(PathBuf) -> bool,
) -> Result<(), String> {
    let mut command;
    if cfg!(target_os = "macos") {
        command = Command::new("/usr/bin/mdfind");
        command.args(["-0", "-onlyin", root, "kMDItemFSName == '*'"]);
    } else if cfg!(windows) {
        command = Command::new("powershell.exe");
        command.args(["-NoProfile","-NonInteractive","-Command",r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false); $c=New-Object System.Data.OleDb.OleDbConnection('Provider=Search.CollatorDSO;Extended Properties="Application=Windows"'); $c.Open(); $q=$c.CreateCommand(); $q.CommandText='SELECT System.ItemPathDisplay FROM SYSTEMINDEX'; $r=$q.ExecuteReader(); while($r.Read()){[Console]::Write($r.GetString(0)+[char]0)}; $c.Close()"#]);
    } else {
        return Err(
            "Native index integration is unavailable on this platform; use Thorough search.".into(),
        );
    }
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(512);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut bytes = Vec::new();
            match reader.read_until(0, &mut bytes) {
                Ok(0) | Err(_) => break,
                _ => {
                    bytes.pop();
                    if tx
                        .send(PathBuf::from(String::from_utf8_lossy(&bytes).into_owned()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
    let start = Instant::now();
    let mut interrupted = false;
    let mut capped = false;
    loop {
        if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(30) {
            interrupted = true;
            let _ = child.kill();
            break;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(p) => {
                if p.starts_with(root) && !visit(p) {
                    capped = true;
                    let _ = child.kill();
                    break;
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

// Accumulate totals only for the active ancestor chain. Closing a directory
// emits its final size once. Never rescan a subtree for each possible match.
fn finish_folders(
    stack: &mut Vec<(usize, FileEntry)>,
    depth: usize,
    visit: &mut impl FnMut(Option<FileEntry>, &str) -> bool,
) -> bool {
    while stack.last().is_some_and(|(level, _)| *level >= depth) {
        let (_, folder) = stack.pop().unwrap();
        if let Some((_, parent)) = stack.last_mut() {
            parent.size = parent.size.saturating_add(folder.size);
        }
        if !visit(Some(folder), "filesystem") {
            return false;
        }
    }
    true
}

fn scan(
    root: &Path,
    q: &Query,
    cancel: &AtomicBool,
    skipped: &mut usize,
    visit: &mut impl FnMut(Option<FileEntry>, &str) -> bool,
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
    while let Some(item) = walk.next() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let Ok(item) = item else {
            *skipped += 1;
            continue;
        };
        let depth = item.depth();
        if !finish_folders(&mut stack, depth, visit) {
            return false;
        }
        let path = item.path();
        let is_dir = item.file_type().is_dir();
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
        let mut file = entry(path, &meta);
        if q.calculate_folder_sizes && is_dir {
            file.size = 0;
            stack.push((depth, file));
            continue;
        }
        if meta.is_file() {
            if let Some((_, parent)) = stack.last_mut() {
                parent.size = parent.size.saturating_add(file.size);
            }
        }
        if !visit(Some(file), "filesystem") {
            return false;
        }
    }
    !cancel.load(Ordering::Relaxed) && finish_folders(&mut stack, 0, visit)
}

pub fn run(
    q: Query,
    matcher: Matcher,
    cancel: Arc<AtomicBool>,
    mut emit: impl FnMut(serde_json::Value),
) {
    let mut seen = HashSet::new();
    let mut batch = Vec::new();
    let mut scanned = 0usize;
    let mut skipped = 0usize;
    let mut count = 0usize;
    let start = Instant::now();
    let mut tick = start;
    let mut warnings = Vec::new();
    {
        let mut visit = |file: Option<FileEntry>, source: &str| {
            scanned += 1;
            if let Some(file) = file {
                if !seen.contains(&file.path) && matcher.matches(&file) {
                    seen.insert(file.path.clone());
                    batch.push(file);
                    count += 1;
                }
            }
            if batch.len() >= 100 || tick.elapsed() > Duration::from_millis(150) {
                emit(
                    serde_json::json!({"type":"batch","rows":batch,"scanned":scanned,"source":source}),
                );
                batch.clear();
                tick = Instant::now();
            }
            count < q.result_limit
        };
        let mut more = true;
        if q.mode != "thorough" {
            for root in &q.roots {
                if !more || cancel.load(Ordering::Relaxed) {
                    break;
                }
                let path = Path::new(root);
                let mut excluded_dirs = std::collections::HashMap::new();
                if let Err(e) = index(root, &cancel, |p| {
                    let row = indexed_entry(&p, path, &q, &mut excluded_dirs);
                    more = visit(row, "index");
                    more
                }) {
                    warnings.push(e);
                }
            }
        }
        if q.mode != "fast" && more {
            for root in &q.roots {
                if !scan(Path::new(root), &q, &cancel, &mut skipped, &mut visit) {
                    break;
                }
            }
        }
    }
    emit(serde_json::json!({"type":"batch","rows":batch,"scanned":scanned,"source":"finished"}));
    emit(
        serde_json::json!({"type":"done","scanned":scanned,"skipped":skipped,"count":count,
        "cancelled":cancel.load(Ordering::Relaxed),"limited":count>=q.result_limit,
        "seconds":start.elapsed().as_secs_f64(),"warnings":warnings}),
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    fn query(root: String) -> Query {
        Query {
            roots: vec![root],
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
    fn run(q: Query, cancel: Arc<AtomicBool>, emit: impl FnMut(serde_json::Value)) {
        let matcher = validate(&q).unwrap();
        super::run(q, matcher, cancel, emit);
    }
    fn matches(f: &FileEntry, rule: &Rule, case: bool) -> bool {
        let mut q = query(String::new());
        q.rules.push(rule.clone());
        q.case_sensitive = case;
        Matcher::compile(&q).unwrap().matches(f)
    }
    fn collect(q: Query) -> (Vec<serde_json::Value>, serde_json::Value) {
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
    fn indexed_results_obey_ancestor_and_depth_checks() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let item = root.join(".hidden").join("Tool.app").join("Test.PDF");
        std::fs::create_dir_all(item.parent().unwrap()).unwrap();
        std::fs::write(&item, "abc").unwrap();
        let mut q = query(root.to_string_lossy().into());
        let find = |q: &Query| indexed_entry(&item, root, q, &mut Default::default());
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

use super::scope::valid;
use regex::{RegexSet, RegexSetBuilder};
use std::{
    borrow::Cow,
    collections::HashSet,
    path::{Path, PathBuf},
};

mod system;

const MAX_STORAGE_MIB: u32 = 8192;

/// Limits are for index connections and document readers, never the whole OS process.
#[derive(Clone, serde::Deserialize, Debug)]
#[serde(default)]
pub struct Policy {
    pub workers: usize,
    pub cache_mib: u32,
    pub storage_mib: u32,
    pub idle: bool,
    pub continuous: bool,
    pub folders: String,
    pub patterns: String,
    pub excluded_paths: Vec<String>,
    pub exclude_system: bool,
    pub documents_only: bool,
    // Older clients only supplied local_index for their opted-in roots.
    pub document_cache: Option<DocumentCache>,
}

#[derive(Clone, serde::Deserialize, Debug)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum DocumentCache {
    Off,
    Folders { folders: Vec<String> },
    Disk { disk: String },
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            workers: 2,
            cache_mib: 4,
            storage_mib: 512,
            idle: false,
            continuous: false,
            folders: String::new(),
            patterns: String::new(),
            excluded_paths: Vec::new(),
            exclude_system: false,
            documents_only: false,
            document_cache: None,
        }
    }
}

#[derive(Debug)]
pub struct Exclusions {
    folders: RegexSet,
    files: RegexSet,
    paths: HashSet<PathBuf>,
    exclude_system: bool,
    documents_only: bool,
}

// Keep native component boundaries, including drive letters and UNC shares.
// The same Windows path may arrive from the picker or a verbatim watcher path.
fn path_key(path: &Path) -> Cow<'_, Path> {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy().to_lowercase();
        let key = if let Some(share) = text.strip_prefix(r"\\?\unc\") {
            PathBuf::from(format!(r"\\{share}"))
        } else {
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        };
        Cow::Owned(key)
    }
    #[cfg(not(windows))]
    Cow::Borrowed(path)
}

impl Policy {
    pub fn exclusions(&self) -> Result<Exclusions, String> {
        if let Some(cache) = &self.document_cache {
            cache.validate()?;
        }
        if ![1, 2, 4].contains(&self.workers)
            || ![2, 4, 8, 16].contains(&self.cache_mib)
            || ![128, 256, 512, 1024, 2048, 4096, MAX_STORAGE_MIB].contains(&self.storage_mib)
        {
            return Err("Invalid index resource settings.".into());
        }
        if self.excluded_paths.iter().map(String::len).sum::<usize>() > 1024 * 1024 {
            return Err("Shorten the excluded folder list to 1 MiB.".into());
        }
        let mut paths = HashSet::new();
        for folder in &self.excluded_paths {
            let path = Path::new(folder);
            if !valid(path) {
                return Err("Choose absolute excluded folders without parent traversal.".into());
            }
            paths.insert(path_key(path).into_owned());
        }
        fn compile(list: &str) -> Result<RegexSet, String> {
            if list.len() > 4096 {
                return Err("Shorten the exclusion list to 4 KiB.".into());
            }
            let globs = list
                .split([',', ';', '\n'])
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| {
                    format!(
                        r"\A{}\z",
                        regex::escape(v).replace(r"\*", ".*").replace(r"\?", ".")
                    )
                });
            RegexSetBuilder::new(globs)
                .case_insensitive(true)
                .dot_matches_new_line(true)
                .size_limit(1024 * 1024)
                .build()
                .map_err(|_| "Simplify the exclusion patterns.".to_owned())
        }
        Ok(Exclusions {
            folders: compile(&self.folders)?,
            files: compile(&self.patterns)?,
            paths,
            exclude_system: self.exclude_system,
            documents_only: self.documents_only,
        })
    }
    // Exclusions validates the user-facing choices before a connection opens.
    // Read the actual page size, including on databases created by older apps.
    pub fn configure(&self, db: &rusqlite::Connection) -> rusqlite::Result<u32> {
        let kib = self.cache_mib.clamp(2, 16) * 1024;
        let size: u32 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let pages = self.storage_mib.clamp(1, MAX_STORAGE_MIB) * (1024 * 1024 / size);
        db.execute_batch(&format!(
            "PRAGMA cache_size=-{kib}; PRAGMA max_page_count={pages}; PRAGMA temp_store=FILE;"
        ))?;
        // Leave up to 4 MiB for watched filename changes and FTS maintenance.
        Ok(pages - (pages / 32).min(4 * 1024 * 1024 / size))
    }
}
impl Exclusions {
    pub(crate) fn active(&self) -> bool {
        self.documents_only
            || self.exclude_system
            || !self.paths.is_empty()
            || !self.folders.is_empty()
            || !self.files.is_empty()
    }

    pub fn excludes(&self, path: &Path, dir: bool) -> bool {
        if self.documents_only && !dir && !crate::matcher::content::supported(path, false) {
            return true;
        }
        if !self.paths.is_empty()
            && (!valid(path) || path_key(path).ancestors().any(|p| self.paths.contains(p)))
        {
            return true;
        }
        if self.exclude_system && system::excluded(path, dir) {
            return true;
        }
        if !dir
            && !self.files.is_empty()
            && path
                .file_name()
                .is_some_and(|n| self.files.is_match(&n.to_string_lossy()))
        {
            return true;
        }
        !self.folders.is_empty()
            && path
                .ancestors()
                .skip(usize::from(!dir))
                .filter_map(Path::file_name)
                .any(|name| self.folders.is_match(&name.to_string_lossy()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_exclusions_keep_siblings_and_disallow_bad_paths() {
        let root = std::env::temp_dir();
        let selected = root.join("Work").join("Archive, 2024");
        let policy = Policy {
            excluded_paths: vec![selected.to_string_lossy().into_owned()],
            ..Policy::default()
        };
        let filter = policy.exclusions().unwrap();
        assert!(filter.active());
        assert!(filter.excludes(&selected, true));
        assert!(filter.excludes(&selected.join("sub/notes.txt"), false));
        assert!(!filter.excludes(&root.join("Work/Archive, 2024a/notes.txt"), false));
        assert!(!filter.excludes(&root.join("Other/Archive, 2024/notes.txt"), false));
        assert!(!filter.excludes(&root.join("Work"), true));
        for path in [
            PathBuf::new(),
            PathBuf::from("relative"),
            root.join("../escape"),
            root.join("bad\0path"),
        ] {
            assert!(Policy {
                excluded_paths: vec![path.to_string_lossy().into_owned()],
                ..Policy::default()
            }
            .exclusions()
            .is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_exclusions_cover_drive_and_unc_aliases() {
        let filter = Policy {
            excluded_paths: vec![r"C:\Private".into(), r"\\host\share\Mail".into()],
            ..Policy::default()
        }
        .exclusions()
        .unwrap();
        assert!(filter.excludes(Path::new("c:/PRIVATE/x.pdf"), false));
        assert!(filter.excludes(Path::new(r"\\?\C:\private\notes.md"), false));
        assert!(filter.excludes(Path::new(r"\\?\UNC\HOST\share\mail\x"), true));
        assert!(!filter.excludes(Path::new(r"C:\Private2"), true));
        assert!(!filter.excludes(Path::new(r"\\host\other\Mail"), true));
    }

    #[test]
    fn optional_filters_default_off_and_work_independently() {
        let policy: Policy = serde_json::from_str("{}").unwrap();
        let defaults = policy.exclusions().unwrap();
        assert!(!defaults.active());
        assert!(!defaults.excludes(Path::new("Thumbs.db"), false));
        let docs = Policy {
            documents_only: true,
            ..Policy::default()
        }
        .exclusions()
        .unwrap();
        assert!(docs.active());
        assert!(!docs.excludes(Path::new("Subfolder"), true));
        assert!(!docs.excludes(Path::new("Report.PDF"), false));
        assert!(docs.excludes(Path::new("image.png"), false));
        assert!(docs.excludes(Path::new("unknown"), false));
        let system = Policy {
            exclude_system: true,
            ..Policy::default()
        }
        .exclusions()
        .unwrap();
        assert!(system.active());
        assert!(system.excludes(Path::new("Thumbs.db"), false));
        assert!(!system.excludes(Path::new("image.png"), false));
    }

    #[test]
    fn storage_budgets_set_sqlite_page_limits_without_raising_memory_targets() {
        assert_eq!(Policy::default().storage_mib, 512);
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let pragma = |name: &str| {
            db.pragma_query_value(None, name, |r| r.get::<_, i64>(0))
                .unwrap()
        };
        let page_size = pragma("page_size");
        for storage_mib in [512, 4096, 8192] {
            let policy = Policy {
                storage_mib,
                ..Policy::default()
            };
            policy.exclusions().unwrap();
            let text_pages = policy.configure(&db).unwrap();
            let bytes = i64::from(storage_mib) * 1024 * 1024;
            assert_eq!(pragma("max_page_count") * page_size, bytes);
            assert_eq!(i64::from(text_pages) * page_size, bytes - 4 * 1024 * 1024);
            assert_eq!(pragma("cache_size"), -4096);
            assert_eq!(policy.workers, 2);
        }
        assert!(Policy {
            storage_mib: 8193,
            ..Policy::default()
        }
        .exclusions()
        .is_err());
    }

    #[test]
    fn exclusions_are_whole_components_and_case_insensitive() {
        let policy = Policy {
            folders: "Build, node_modules".into(),
            patterns: "*.TMP, report-?.pdf".into(),
            ..Policy::default()
        };
        let filter = policy.exclusions().unwrap();
        assert!(filter.active());
        assert!(filter.excludes(Path::new("work/build/a.txt"), false));
        assert!(filter.excludes(Path::new("Work/Build"), true));
        assert!(filter.excludes(Path::new("Work/report-2.PDF"), false));
        assert!(filter.excludes(Path::new("notes.tmp"), false));
        assert!(!filter.excludes(Path::new("Work/Build2/report-12.pdf"), false));
        assert!(!filter.excludes(Path::new("notes.tmp"), true));
        assert!(Policy {
            workers: 100,
            ..policy
        }
        .exclusions()
        .is_err());
    }
}

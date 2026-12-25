use regex::{RegexSet, RegexSetBuilder};
use std::path::Path;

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
        }
    }
}

#[derive(Debug)]
pub struct Exclusions {
    folders: RegexSet,
    files: RegexSet,
}

impl Policy {
    pub fn exclusions(&self) -> Result<Exclusions, String> {
        if ![1, 2, 4].contains(&self.workers)
            || ![2, 4, 8, 16].contains(&self.cache_mib)
            || ![128, 256, 512, 1024, 2048, 4096].contains(&self.storage_mib)
        {
            return Err("Invalid index resource settings.".into());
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
        })
    }
    // Exclusions validates the user-facing choices before a connection opens.
    // Read the actual page size, including on databases created by older apps.
    pub fn configure(&self, db: &rusqlite::Connection) -> rusqlite::Result<u32> {
        let kib = self.cache_mib.clamp(2, 16) * 1024;
        let size: u32 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let pages = self.storage_mib.clamp(1, 4096) * (1024 * 1024 / size);
        db.execute_batch(&format!(
            "PRAGMA cache_size=-{kib}; PRAGMA max_page_count={pages}; PRAGMA temp_store=FILE;"
        ))?;
        // Leave up to 4 MiB for watched filename changes and FTS maintenance.
        Ok(pages - (pages / 32).min(4 * 1024 * 1024 / size))
    }
}
impl Exclusions {
    pub fn excludes(&self, path: &Path, dir: bool) -> bool {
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
    fn exclusions_are_whole_components_and_case_insensitive() {
        let policy = Policy {
            folders: "Build, node_modules".into(),
            patterns: "*.TMP, report-?.pdf".into(),
            ..Policy::default()
        };
        let filter = policy.exclusions().unwrap();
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

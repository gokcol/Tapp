#[cfg(test)]
use crate::search::FileEntry;
use crate::search::{kind, millis, Query, Rule};
use regex::{Regex, RegexBuilder};
use std::{borrow::Cow, fs::Metadata, path::Path};
use unicode_normalization::{
    char::is_combining_mark, is_nfc_quick, IsNormalized, UnicodeNormalization,
};
pub mod content;

#[derive(Debug)]
pub struct Matcher {
    any: bool,
    exclusions: content::local::policy::Exclusions,
    cached_only: bool,
    ocr: String,
    fold: Fold,
    path_rules: Vec<Condition>,
    metadata_rules: Vec<Condition>,
    content_rules: Vec<content::ContentRule>,
}

impl Matcher {
    pub fn compile(q: &Query) -> Result<Self, String> {
        let fold = Fold {
            case_sensitive: q.case_sensitive,
            diacritics_sensitive: q.diacritics_sensitive,
            turkish: q.language == "tr",
        };
        let mut matcher = Self {
            any: q.any,
            exclusions: q.policy.exclusions()?,
            cached_only: q.mode == "local",
            ocr: q.ocr_language.clone(),
            fold,
            path_rules: Vec::new(),
            metadata_rules: Vec::new(),
            content_rules: Vec::new(),
        };
        // Live Smart previews stay cheap. Load a model only for the full
        // search or a rule explicitly requesting semantic retrieval.
        let use_model = !q.live_preview || q.rules.iter().any(|rule| rule.op == "semantic");
        for rule in &q.rules {
            if matches!(rule.field.as_str(), "content" | "name_or_content") {
                let compiled = content::ContentRule::compile(
                    rule,
                    &matcher.fold,
                    q.index_file
                        .as_deref()
                        .filter(|_| use_model)
                        .and_then(Path::parent),
                    &q.model,
                    &q.policy,
                    &matcher.content_rules,
                )?;
                matcher.content_rules.push(compiled);
                continue;
            }
            let condition = Condition::compile(rule, &matcher.fold)?;
            if condition.path_only() {
                matcher.path_rules.push(condition);
            } else {
                matcher.metadata_rules.push(condition);
            }
        }
        Ok(matcher)
    }

    fn test(&self, rules: &[Condition], item: &Candidate) -> bool {
        let check = |r: &Condition| r.matches(item, &self.fold);
        if self.any {
            rules.iter().any(check)
        } else {
            rules.iter().all(check)
        }
    }

    /// A mixed OR can always be rescued by a metadata rule. In that case
    /// defer the entire test until metadata is available.
    pub fn could_match_path(&self, path: &Path) -> bool {
        if self.requires_document() && !content::supported(path, !self.ocr.is_empty()) {
            return false;
        }
        self.path_rules.is_empty()
            || (self.any && (!self.metadata_rules.is_empty() || self.has_content()))
            || self.test(&self.path_rules, &Candidate::Path(path))
    }

    pub fn excluded_from_index(&self, path: &Path, dir: bool) -> bool {
        self.exclusions.excludes(path, dir)
    }
    pub fn has_content(&self) -> bool {
        !self.content_rules.is_empty()
    }

    // A positive name/metadata alternative can match an unsupported file.
    fn requires_document(&self) -> bool {
        self.has_content()
            && if self.any {
                self.path_rules.is_empty()
                    && self.metadata_rules.is_empty()
                    && self.content_rules.iter().all(|r| !r.allow_name)
            } else {
                self.content_rules.iter().any(|r| !r.allow_name)
            }
    }

    /// Only for the same path that just passed could_match_path.
    pub fn matches_after_path(&self, path: &Path, meta: &Metadata, size: Option<u64>) -> bool {
        if self.metadata_rules.is_empty() {
            return true;
        }
        let item = Candidate::WithMetadata(path, meta, size);
        self.test(&self.metadata_rules, &item) || (self.any && self.test(&self.path_rules, &item))
    }

    pub fn matches_path(&self, path: &Path, meta: &Metadata, size: Option<u64>) -> bool {
        self.could_match_path(path) && self.matches_after_path(path, meta, size)
    }

    #[cfg(test)]
    pub fn matches(&self, f: &FileEntry) -> bool {
        let item = Candidate::Entry(f);
        if self.any {
            (self.path_rules.is_empty() && self.metadata_rules.is_empty())
                || self.test(&self.path_rules, &item)
                || self.test(&self.metadata_rules, &item)
        } else {
            self.test(&self.path_rules, &item) && self.test(&self.metadata_rules, &item)
        }
    }
}

// Only decode the component or timestamp used by a rule. UTF-8 paths and
// names stay borrowed, including when a non-UTF-8 parent contains a valid name.
enum Candidate<'a> {
    Path(&'a Path),
    WithMetadata(&'a Path, &'a Metadata, Option<u64>),
    #[cfg(test)]
    Entry(&'a FileEntry),
}

impl Candidate<'_> {
    fn path(&self) -> &Path {
        match self {
            Self::Path(path) | Self::WithMetadata(path, ..) => path,
            #[cfg(test)]
            Self::Entry(f) => Path::new(&f.path),
        }
    }

    fn name(&self) -> Cow<'_, str> {
        #[cfg(test)]
        if let Self::Entry(f) = self {
            return Cow::Borrowed(&f.name);
        }
        let path = self.path();
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
    }

    fn stem(&self) -> Cow<'_, str> {
        #[cfg(test)]
        if let Self::Entry(f) = self {
            return Path::new(&f.name)
                .file_stem()
                .unwrap_or(f.name.as_ref())
                .to_string_lossy();
        }
        let path = self.path();
        path.file_stem()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
    }

    fn extension(&self) -> Cow<'_, str> {
        #[cfg(test)]
        if let Self::Entry(f) = self {
            return Cow::Borrowed(&f.extension);
        }
        self.path()
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
    }

    fn kind(&self) -> &str {
        match self {
            Self::WithMetadata(_, meta, _) => kind(meta),
            #[cfg(test)]
            Self::Entry(f) => &f.kind,
            Self::Path(_) => unreachable!("kind requires metadata"),
        }
    }

    fn number(&self, field: &NumberField) -> Option<u64> {
        match self {
            Self::WithMetadata(_, meta, size) => match field {
                NumberField::Size => Some(size.unwrap_or_else(|| meta.len())),
                NumberField::Modified => Some(meta.modified().map(millis).unwrap_or(0)),
                NumberField::Created => meta.created().ok().map(millis),
                NumberField::Accessed => meta.accessed().ok().map(millis),
            },
            #[cfg(test)]
            Self::Entry(f) => match field {
                NumberField::Size => Some(f.size),
                NumberField::Modified => Some(f.modified),
                NumberField::Created => f.created,
                NumberField::Accessed => f.accessed,
            },
            Self::Path(_) => unreachable!("numeric fields require metadata"),
        }
    }
}

#[derive(Debug)]
struct Fold {
    case_sensitive: bool,
    diacritics_sensitive: bool,
    turkish: bool,
}

impl Fold {
    fn with_text<T>(&self, text: &str, regex: bool, apply: impl FnOnce(&str) -> T) -> T {
        // The regex engine handles its own case flags. Lowercasing regex source
        // would change escapes such as \D and break Unicode property names.
        let lower = !self.case_sensitive && !regex;
        if text.is_ascii() {
            if !lower {
                return apply(text);
            }
            if !self.turkish || !text.contains('I') {
                return with_ascii_lowercase(text, apply);
            }
        }
        // Compose first so an I followed by a combining dot is treated as İ
        // before Turkish casing or stripping accents.
        let mut s = if is_nfc_quick(text.chars()) == IsNormalized::Yes {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.nfc().collect::<String>())
        };
        if lower {
            if self.turkish && s.contains(['I', 'İ']) {
                s = Cow::Owned(s.replace('I', "ı").replace('İ', "i"));
            }
            s = Cow::Owned(s.to_lowercase());
        }
        if !self.diacritics_sensitive {
            s = Cow::Owned(s.nfd().filter(|c| !is_combining_mark(*c)).nfc().collect());
        }
        apply(&s)
    }
}

// Mixed-case file names and extensions are common. Borrow lowercase text as
// is, and keep short conversions on the stack even for case-insensitive globs.
fn with_ascii_lowercase<T>(text: &str, apply: impl FnOnce(&str) -> T) -> T {
    if !text.bytes().any(|b| b.is_ascii_uppercase()) {
        return apply(text);
    }
    if text.len() > 256 {
        return apply(&text.to_ascii_lowercase());
    }
    let mut buffer = [0; 256];
    let bytes = &mut buffer[..text.len()];
    bytes.copy_from_slice(text.as_bytes());
    bytes.make_ascii_lowercase();
    apply(std::str::from_utf8(bytes).expect("ASCII folding preserves UTF-8"))
}

#[derive(Debug)]
enum Condition {
    Number(NumberField, Comparison),
    Text {
        field: TextField,
        pattern: Pattern,
        negate: bool,
    },
}

#[derive(Debug)]
enum NumberField {
    Size,
    Modified,
    Created,
    Accessed,
}

#[derive(Debug)]
enum TextField {
    Name,
    Stem,
    Extension,
    Path,
    Folder,
    Kind,
    Category,
}

impl Condition {
    fn compile(r: &Rule, fold: &Fold) -> Result<Self, String> {
        let field = match r.field.as_str() {
            "size" => return Ok(Self::Number(NumberField::Size, Comparison::compile(r)?)),
            "modified" => return Ok(Self::Number(NumberField::Modified, Comparison::compile(r)?)),
            "created" => return Ok(Self::Number(NumberField::Created, Comparison::compile(r)?)),
            "accessed" => return Ok(Self::Number(NumberField::Accessed, Comparison::compile(r)?)),
            "name" => TextField::Name,
            "stem" => TextField::Stem,
            "extension" => TextField::Extension,
            "path" => TextField::Path,
            "folder" => TextField::Folder,
            "kind" => TextField::Kind,
            "category" => TextField::Category,
            _ => return Err("Unsupported field".into()),
        };
        Ok(Self::Text {
            field,
            pattern: Pattern::compile(r, fold)?,
            negate: matches!(r.op.as_str(), "not_contains" | "not_regex"),
        })
    }

    fn path_only(&self) -> bool {
        matches!(
            self,
            Self::Text {
                field: TextField::Name
                    | TextField::Stem
                    | TextField::Extension
                    | TextField::Path
                    | TextField::Folder,
                ..
            }
        )
    }

    fn matches(&self, f: &Candidate, fold: &Fold) -> bool {
        match self {
            Self::Number(field, comparison) => {
                f.number(field).is_some_and(|n| comparison.matches(n))
            }
            Self::Text {
                field,
                pattern,
                negate,
            } => {
                let test = |s: &str| pattern.matches(s, fold);
                let found = match field {
                    TextField::Name => test(&f.name()),
                    TextField::Stem => test(&f.stem()),
                    TextField::Extension => test(&f.extension()),
                    TextField::Path => test(&f.path().to_string_lossy()),
                    TextField::Kind => test(f.kind()),
                    TextField::Category if f.kind() == "file" => test(category(&f.extension())),
                    TextField::Category => return false,
                    // Apply negation after examining all ancestors. An excluded
                    // directory anywhere in the path must reject the entry.
                    TextField::Folder => f
                        .path()
                        .ancestors()
                        .skip(1)
                        .filter_map(Path::file_name)
                        .any(|s| test(&s.to_string_lossy())),
                };
                found != *negate
            }
        }
    }
}

#[derive(Debug)]
enum Comparison {
    Greater(f64),
    Less(f64),
    Equals(f64),
    Within(i64, i64),
}

impl Comparison {
    fn compile(r: &Rule) -> Result<Self, String> {
        if r.op == "within" && r.field != "size" {
            let error = "Expected an inclusive date range in milliseconds";
            let (start, end) = r.value.split_once(',').ok_or(error)?;
            let parse = |s: &str| s.trim().parse::<i64>().map_err(|_| error);
            let (start, end) = (parse(start)?, parse(end)?);
            if end < start {
                return Err("End date precedes start date".into());
            }
            return Ok(Self::Within(start, end));
        }
        let value = r
            .value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (r.field != "size" || *v >= 0.0))
            .ok_or_else(|| format!("{} requires a valid number", r.field))?;
        match r.op.as_str() {
            "greater" | "after" => Ok(Self::Greater(value)),
            "less" | "before" => Ok(Self::Less(value)),
            "equals" => Ok(Self::Equals(value)),
            _ => Err("Unsupported numeric operator".into()),
        }
    }

    fn matches(&self, n: u64) -> bool {
        match *self {
            Self::Greater(v) => (n as f64) > v,
            Self::Less(v) => (n as f64) < v,
            Self::Equals(v) => n as f64 == v,
            Self::Within(start, end) => (start as i128..=end as i128).contains(&(n as i128)),
        }
    }
}

#[derive(Debug)]
enum Pattern {
    ContainsAll(Vec<String>),
    Words(Vec<Regex>),
    Any(LiteralOp, Vec<String>),
    Regex(Regex),
    Glob(Regex),
}

#[derive(Debug)]
enum LiteralOp {
    Contains,
    Starts,
    Ends,
    Equals,
}

impl Pattern {
    fn compile(r: &Rule, fold: &Fold) -> Result<Self, String> {
        let op = r.op.as_str();
        if matches!(op, "regex" | "not_regex") {
            return fold.with_text(&r.value, true, |pattern| {
                RegexBuilder::new(pattern)
                    .case_insensitive(!fold.case_sensitive)
                    .build()
                    .map(Self::Regex)
                    .map_err(|e| e.to_string())
            });
        }
        let value = fold.with_text(&r.value, false, str::to_owned);
        if op == "glob" {
            let escaped = regex::escape(&value)
                .replace("\\*", ".*")
                .replace("\\?", ".");
            return RegexBuilder::new(&format!(r"\A{escaped}\z"))
                .dot_matches_new_line(true)
                .build()
                .map(Self::Glob)
                .map_err(|e| e.to_string());
        }
        if matches!(op, "contains_all" | "words") {
            if value.trim().is_empty() {
                return Err("Enter at least one search term".into());
            }
            let terms = value.split_whitespace();
            if op == "words" {
                // Check only the outside edges so punctuation in terms like
                // "C++" remains literal and "C++17" is not a whole-word hit.
                let words = terms
                    .map(|word| Regex::new(&format!(r"(?:^|\W){}(?:$|\W)", regex::escape(word))))
                    .collect::<Result<_, _>>()
                    .map_err(|e| e.to_string())?;
                return Ok(Self::Words(words));
            }
            return Ok(Self::ContainsAll(terms.map(str::to_owned).collect()));
        }
        let literal = match op {
            "contains" | "not_contains" | "contains_any" => LiteralOp::Contains,
            "starts" | "starts_any" => LiteralOp::Starts,
            "ends" | "ends_any" => LiteralOp::Ends,
            "equals" | "equals_any" => LiteralOp::Equals,
            _ => return Err("Unsupported text operator".into()),
        };
        let values = if op.ends_with("_any") {
            value
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        } else {
            vec![value]
        };
        if values.is_empty() {
            return Err("Enter at least one list item".into());
        }
        Ok(Self::Any(literal, values))
    }

    fn matches(&self, s: &str, fold: &Fold) -> bool {
        fold.with_text(s, matches!(self, Self::Regex(_)), |s| match self {
            Self::ContainsAll(terms) => terms.iter().all(|v| s.contains(v)),
            Self::Words(words) => words.iter().all(|re| re.is_match(s)),
            Self::Any(op, values) => values.iter().any(|v| match op {
                LiteralOp::Contains => s.contains(v),
                LiteralOp::Starts => s.starts_with(v),
                LiteralOp::Ends => s.ends_with(v),
                LiteralOp::Equals => s == v,
            }),
            Self::Regex(re) | Self::Glob(re) => re.is_match(s),
        })
    }
}

fn category(extension: &str) -> &'static str {
    with_ascii_lowercase(extension, |ext| match ext {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic"
        | "heif" | "avif" | "ico" | "raw" | "dng" | "cr2" | "nef" | "psd" => "image",
        "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "wmv" | "flv" | "mpeg" | "mpg" | "3gp"
        | "m2ts" => "video",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "aiff" | "wma" | "mid"
        | "midi" => "audio",
        "pdf" | "doc" | "docx" | "docm" | "rtf" | "odt" | "pages" | "txt" | "md" | "markdown"
        | "epub" => "document",
        "xls" | "xlsx" | "xlsm" | "xlsb" | "csv" | "tsv" | "ods" | "numbers" => "spreadsheet",
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "key" => "presentation",
        "zip" | "rar" | "7z" | "tar" | "tgz" | "gz" | "bz2" | "xz" | "zst" | "dmg" | "iso" => {
            "archive"
        }
        "js" | "mjs" | "cjs" | "ts" | "jsx" | "tsx" | "py" | "rb" | "java" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "rs" | "go" | "swift" | "kt" | "php" | "sh" | "ps1" | "sql" | "html"
        | "htm" | "css" | "json" | "xml" | "yml" | "yaml" => "code",
        _ => "other",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(field: &str, op: &str, value: &str) -> Query {
        Query {
            within: None,
            related: None,
            live_preview: false,
            model: String::new(),
            roots: vec![],
            local_index: false,
            policy: Default::default(),
            index_file: None,
            ocr_language: String::new(),
            rules: vec![Rule {
                field: field.into(),
                op: op.into(),
                value: value.into(),
            }],
            mode: "thorough".into(),
            any: false,
            hidden: false,
            packages: false,
            case_sensitive: false,
            diacritics_sensitive: true,
            language: "en".into(),
            max_depth: 10,
            result_limit: 50_000,
            include_trash: false,
            calculate_folder_sizes: false,
        }
    }

    fn file(name: &str) -> FileEntry {
        FileEntry {
            matches: None,
            name: name.into(),
            path: format!("/Files/Reports/Annual/{name}"),
            extension: Path::new(name)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            kind: "file".into(),
            size: 512,
            modified: 100,
            created: Some(90),
            accessed: None,
        }
    }

    fn test(f: &FileEntry, field: &str, op: &str, value: &str) -> bool {
        Matcher::compile(&query(field, op, value))
            .unwrap()
            .matches(f)
    }

    #[test]
    fn prefilter_rejects_only_definite_nonmatches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Report.PDF");
        std::fs::write(&path, b"123").unwrap();
        let meta = path.symlink_metadata().unwrap();
        // The first two columns are the prefilter and final answers. Check
        // both entry points so the staged and single-pass scans cannot diverge.
        let check = |q: &Query, possible: bool, found: bool| {
            let matcher = Matcher::compile(q).unwrap();
            let passed = matcher.could_match_path(&path);
            assert_eq!(passed, possible);
            assert_eq!(matcher.matches_path(&path, &meta, None), found);
            if passed {
                assert_eq!(matcher.matches_after_path(&path, &meta, None), found);
            }
        };
        let mut q = query("extension", "equals", "png");
        check(&q, false, false);
        q.rules.extend(query("size", "equals", "3").rules);
        check(&q, false, false);
        q.any = true;
        check(&q, true, true);
        q.rules[1].value = "4".into();
        check(&q, true, false);
        q.rules[0].value = "pdf".into();
        check(&q, true, true);
        q.any = false;
        check(&q, true, false);
        q.rules.pop();
        q.rules.extend(query("stem", "not_regex", "^Report$").rules);
        check(&q, false, false);
        q.any = true;
        check(&q, true, true);
        q.rules[0].value = "jpg".into();
        check(&q, false, false);
        q.rules.clear();
        check(&q, true, true);
        q.any = false;
        check(&q, true, true);
    }

    #[test]
    fn staged_matching_defers_metadata_and_uses_final_folder_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("folder.jpg");
        std::fs::create_dir(&path).unwrap();
        let meta = path.symlink_metadata().unwrap();
        let bytes = meta.len() + 1;
        let timestamp = millis(meta.modified().unwrap());
        let mut q = query("kind", "equals", "folder");
        q.rules
            .extend(query("size", "equals", &bytes.to_string()).rules);
        q.rules
            .extend(query("modified", "equals", &timestamp.to_string()).rules);
        let m = Matcher::compile(&q).unwrap();
        assert!(m.could_match_path(&path));
        assert!(!m.matches_after_path(&path, &meta, None));
        assert!(m.matches_after_path(&path, &meta, Some(bytes)));
        assert!(m.matches_path(&path, &meta, Some(bytes)));

        let category = Matcher::compile(&query("category", "equals", "image")).unwrap();
        assert!(category.could_match_path(&path));
        assert!(!category.matches_path(&path, &meta, None));
        let image = path.join("photo.JPG");
        std::fs::write(&image, b"").unwrap();
        assert!(category.matches_path(&image, &image.symlink_metadata().unwrap(), None));
    }

    #[test]
    fn prefilter_borrows_names_and_matches_individual_ancestor_folders() {
        let path = Path::new("/Reports/Current/Cafe\u{301}.tar.gz");
        let item = Candidate::Path(path);
        assert!(matches!(item.name(), Cow::Borrowed(_)));
        assert!(matches!(item.stem(), Cow::Borrowed(_)));
        assert!(matches!(item.extension(), Cow::Borrowed(_)));
        let mut q = query("name", "glob", "Café.*");
        q.rules.extend(query("extension", "equals", "gz").rules);
        q.rules.extend(query("stem", "equals", "Café.tar").rules);
        q.rules.extend(query("path", "contains", "Current").rules);
        q.rules.extend(query("folder", "equals", "Reports").rules);
        assert!(Matcher::compile(&q).unwrap().could_match_path(path));
        q.rules
            .extend(query("folder", "not_contains", "Reports").rules);
        assert!(!Matcher::compile(&q).unwrap().could_match_path(path));
    }

    #[test]
    fn short_and_long_paths_have_identical_case_handling() {
        for len in [255, 256, 257, 512] {
            let path = format!("{}FILE.PDF", "A".repeat(len - 8));
            let mut q = query("path", "ends", "file.pdf");
            assert!(Matcher::compile(&q)
                .unwrap()
                .could_match_path(Path::new(&path)));
            q.case_sensitive = true;
            assert!(!Matcher::compile(&q)
                .unwrap()
                .could_match_path(Path::new(&path)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn prefilter_handles_non_utf8_like_displayed_results() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let path = Path::new(OsStr::from_bytes(b"parent\xff/file\xfe.txt"));
        let mut q = query("folder", "equals", "parent\u{fffd}");
        q.rules
            .extend(query("stem", "equals", "file\u{fffd}").rules);
        q.rules
            .extend(query("name", "equals", "file\u{fffd}.txt").rules);
        assert!(Matcher::compile(&q).unwrap().could_match_path(path));
        assert!(matches!(
            Candidate::Path(path).extension(),
            Cow::Borrowed("txt")
        ));
    }

    #[test]
    fn phrases_fragments_and_whole_words_are_distinct() {
        let f = file("École Parisienne 2026.pdf");
        assert!(!test(&f, "name", "contains", "école 2026"));
        assert!(test(&f, "name", "contains_all", "2026  école\tParis"));
        assert!(!test(&f, "name", "contains_all", "Paris 2025"));
        assert!(test(&f, "name", "words", "2026 école"));
        assert!(!test(&f, "name", "words", "Paris"));
        assert!(!test(&f, "name", "words", "cole"));
        assert!(test(&file("C++ notes.txt"), "name", "words", "C++"));
        assert!(!test(&file("C++17 notes.txt"), "name", "words", "C++"));
    }

    #[test]
    fn lists_trim_items_ignore_empty_terms_and_preserve_phrases() {
        let f = file("Annual Report.PDF");
        assert!(test(&f, "extension", "equals_any", " DOCX, pdf, "));
        assert!(test(&f, "name", "contains_any", "draft, ual Rep"));
        assert!(test(&f, "stem", "starts_any", "Annual Re, draft"));
        assert!(test(&f, "name", "ends_any", "txt, .pdf"));
        assert!(!test(&f, "name", "contains_any", "draft,, other,"));
        let mut q = query("extension", "equals_any", "docx, pdf");
        q.case_sensitive = true;
        assert!(!Matcher::compile(&q).unwrap().matches(&f));
    }

    #[test]
    fn unicode_normalization_respects_accents_and_turkish_i() {
        let f = file("Cafe\u{301}.PDF");
        assert!(test(&f, "stem", "equals", "CAFÉ"));
        assert!(!test(&f, "stem", "equals", "Cafe"));
        let mut q = query("name", "glob", "cafE.???");
        q.diacritics_sensitive = false;
        assert!(Matcher::compile(&q).unwrap().matches(&f));
        q.language = "tr".into();
        q.rules[0].value = "ışık-iz*".into();
        let m = Matcher::compile(&q).unwrap();
        assert!(m.matches(&file("IŞIK-I\u{307}ZMİR.pdf")));
        assert!(!m.matches(&file("İŞİK-IZMIR.pdf")));
    }

    #[test]
    fn regex_syntax_survives_case_and_accent_folding() {
        let f = file("Café.PDF");
        let mut q = query("stem", "regex", r"^(?-i:\p{Lu})\D{2}é$");
        q.diacritics_sensitive = false;
        let m = Matcher::compile(&q).unwrap();
        assert!(m.matches(&f));
        assert!(!m.matches(&file("cafe.txt")));
        assert!(!test(&f, "extension", "not_regex", r"^pdf$"));
        assert!(test(&f, "name", "not_regex", r"\d"));
        assert!(!test(&f, "name", "glob", "*[fp]df"));
    }

    #[test]
    fn stem_and_folder_use_individual_components() {
        let f = file("backup.tar.gz");
        assert!(test(&f, "stem", "equals", "backup.tar"));
        assert!(test(&file(".env"), "stem", "equals", ".env"));
        assert!(test(&f, "folder", "equals", "reports"));
        assert!(!test(&f, "folder", "contains", "Reports/Annual"));
        assert!(!test(&f, "folder", "not_contains", "report"));
        assert!(!test(&f, "folder", "not_regex", "^annual$"));
        assert!(test(&f, "folder", "not_contains", "backup"));
    }

    #[test]
    fn categories_ignore_extension_case_and_exclude_directories() {
        for (ext, kind) in [
            ("HEIC", "image"),
            ("mp4", "video"),
            ("wav", "audio"),
            ("Pdf", "document"),
            ("xlsx", "spreadsheet"),
            ("pptx", "presentation"),
            ("zip", "archive"),
            ("rs", "code"),
            ("unknown", "other"),
        ] {
            assert!(test(
                &file(&format!("test.{ext}")),
                "category",
                "equals",
                kind
            ));
        }
        let mut folder = file("photos.jpg");
        folder.kind = "folder".into();
        assert!(!test(&folder, "category", "equals", "image"));
        assert!(!test(&folder, "category", "not_contains", "other"));
    }

    #[test]
    fn dates_use_inclusive_ranges_and_require_metadata() {
        let f = file("data");
        assert!(test(&f, "modified", "within", "90,100"));
        assert!(test(&f, "created", "within", "90,100"));
        assert!(!test(&f, "accessed", "within", "0,100"));
        assert!(!test(&f, "modified", "within", "0,99"));
        assert!(!test(&f, "modified", "after", "100"));
        assert!(test(&f, "created", "before", "100"));
        assert!(test(&f, "size", "greater", "511.5"));
    }

    #[test]
    fn match_mode_applies_across_rules_and_empty_queries_match_everything() {
        let f = file("scan.pdf");
        let mut q = query("extension", "equals", "pdf");
        q.rules.extend(query("size", "less", "100").rules);
        assert!(!Matcher::compile(&q).unwrap().matches(&f));
        q.any = true;
        assert!(Matcher::compile(&q).unwrap().matches(&f));
        q.rules.clear();
        assert!(Matcher::compile(&q).unwrap().matches(&f));
    }

    #[test]
    fn invalid_rules_are_rejected_before_searching() {
        for (field, op, value) in [
            ("missing", "contains", "foo"),
            ("name", "unknown", "foo"),
            ("name", "not_regex", "["),
            ("name", "greater", "1"),
            ("name", "equals_any", " , ,"),
            ("name", "contains_all", "  "),
            ("size", "contains", "1"),
            ("size", "less", "-1"),
            ("size", "within", "1,2"),
            ("size", "equals", "NaN"),
            ("created", "after", "inf"),
            ("modified", "within", "10,1"),
            ("modified", "within", "0,1,2"),
            ("accessed", "within", "0,NaN"),
        ] {
            assert!(
                Matcher::compile(&query(field, op, value)).is_err(),
                "{field} {op} {value}"
            );
        }
    }
}

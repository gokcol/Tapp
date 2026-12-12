use crate::search::{FileEntry, Query, Rule};
use regex::{Regex, RegexBuilder};
use std::{borrow::Cow, path::Path};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

#[derive(Debug)]
pub struct Matcher {
    any: bool,
    fold: Fold,
    rules: Vec<Condition>,
}

impl Matcher {
    pub fn compile(q: &Query) -> Result<Self, String> {
        let fold = Fold {
            case_sensitive: q.case_sensitive,
            diacritics_sensitive: q.diacritics_sensitive,
            turkish: q.language == "tr",
        };
        let rules = q
            .rules
            .iter()
            .map(|r| Condition::compile(r, &fold))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            any: q.any,
            fold,
            rules,
        })
    }

    pub fn matches(&self, f: &FileEntry) -> bool {
        let test = |r: &Condition| r.matches(f, &self.fold);
        if self.any && !self.rules.is_empty() {
            self.rules.iter().any(test)
        } else {
            self.rules.iter().all(test)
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
    fn text<'a>(&self, text: &'a str, regex: bool) -> Cow<'a, str> {
        // The regex engine handles its own case flags. Lowercasing regex source
        // would change escapes such as \D and break Unicode property names.
        let lower = !self.case_sensitive && !regex;
        if text.is_ascii() {
            if !lower || !text.bytes().any(|b| b.is_ascii_uppercase()) {
                return Cow::Borrowed(text);
            }
            if !self.turkish || !text.contains('I') {
                return Cow::Owned(text.to_ascii_lowercase());
            }
        }
        // Compose first so an I followed by a combining dot is treated as İ
        // before Turkish casing or stripping accents.
        let mut s = text.nfc().collect::<String>();
        if lower {
            if self.turkish {
                s = s.replace('I', "ı").replace('İ', "i");
            }
            s = s.to_lowercase();
        }
        if !self.diacritics_sensitive {
            s = s.nfd().filter(|c| !is_combining_mark(*c)).nfc().collect();
        }
        Cow::Owned(s)
    }
}

#[derive(Debug)]
enum Condition {
    Number(fn(&FileEntry) -> Option<u64>, Comparison),
    Text {
        field: TextField,
        pattern: Pattern,
        negate: bool,
    },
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
            "size" => return Ok(Self::Number(|f| Some(f.size), Comparison::compile(r)?)),
            "modified" => return Ok(Self::Number(|f| Some(f.modified), Comparison::compile(r)?)),
            "created" => return Ok(Self::Number(|f| f.created, Comparison::compile(r)?)),
            "accessed" => return Ok(Self::Number(|f| f.accessed, Comparison::compile(r)?)),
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

    fn matches(&self, f: &FileEntry, fold: &Fold) -> bool {
        match self {
            Self::Number(get, comparison) => get(f).is_some_and(|n| comparison.matches(n)),
            Self::Text {
                field,
                pattern,
                negate,
            } => {
                let test = |s: &str| pattern.matches(s, fold);
                let found = match field {
                    TextField::Name => test(&f.name),
                    TextField::Stem => test(
                        Path::new(&f.name)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&f.name),
                    ),
                    TextField::Extension => test(&f.extension),
                    TextField::Path => test(&f.path),
                    TextField::Kind => test(&f.kind),
                    TextField::Category if f.kind == "file" => test(category(&f.extension)),
                    TextField::Category => return false,
                    // Apply negation after examining all ancestors. An excluded
                    // directory anywhere in the path must reject the entry.
                    TextField::Folder => Path::new(&f.path)
                        .ancestors()
                        .skip(1)
                        .filter_map(|p| p.file_name()?.to_str())
                        .any(test),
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
            return RegexBuilder::new(&fold.text(&r.value, true))
                .case_insensitive(!fold.case_sensitive)
                .build()
                .map(Self::Regex)
                .map_err(|e| e.to_string());
        }
        let value = fold.text(&r.value, false);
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
            vec![value.into_owned()]
        };
        if values.is_empty() {
            return Err("Enter at least one list item".into());
        }
        Ok(Self::Any(literal, values))
    }

    fn matches(&self, s: &str, fold: &Fold) -> bool {
        let s = fold.text(s, matches!(self, Self::Regex(_)));
        match self {
            Self::ContainsAll(terms) => terms.iter().all(|v| s.contains(v)),
            Self::Words(words) => words.iter().all(|re| re.is_match(&s)),
            Self::Any(op, values) => values.iter().any(|v| match op {
                LiteralOp::Contains => s.contains(v),
                LiteralOp::Starts => s.starts_with(v),
                LiteralOp::Ends => s.ends_with(v),
                LiteralOp::Equals => s == *v,
            }),
            Self::Regex(re) | Self::Glob(re) => re.is_match(&s),
        }
    }
}

fn category(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic"
        | "heif" | "avif" | "ico" | "raw" | "dng" | "cr2" | "nef" | "psd" => "image",
        "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "wmv" | "flv" | "mpeg" | "mpg" | "3gp"
        | "m2ts" => "video",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "aiff" | "wma" | "mid"
        | "midi" => "audio",
        "pdf" | "doc" | "docx" | "docm" | "rtf" | "odt" | "pages" | "txt" | "md" | "epub" => {
            "document"
        }
        "xls" | "xlsx" | "xlsm" | "xlsb" | "csv" | "tsv" | "ods" | "numbers" => "spreadsheet",
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "key" => "presentation",
        "zip" | "rar" | "7z" | "tar" | "tgz" | "gz" | "bz2" | "xz" | "zst" | "dmg" | "iso" => {
            "archive"
        }
        "js" | "mjs" | "cjs" | "ts" | "jsx" | "tsx" | "py" | "rb" | "java" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "rs" | "go" | "swift" | "kt" | "php" | "sh" | "ps1" | "sql" | "html"
        | "css" | "json" | "xml" | "yml" | "yaml" => "code",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(field: &str, op: &str, value: &str) -> Query {
        Query {
            roots: vec![],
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

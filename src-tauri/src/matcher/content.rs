//! Read a supported document at most once per search, after cheaper checks.
//! Only short original-text excerpts cross the webview boundary.
use super::{Candidate, Fold, Matcher};
use crate::search::Rule;
use regex::{Regex, RegexBuilder};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{Metadata, OpenOptions},
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_PREVIEWS: usize = 5;

#[derive(Clone, Serialize, Debug)]
pub struct Preview {
    location: String,
    before: String,
    hit: String,
    after: String,
}

#[derive(Clone, Serialize, Debug, Default)]
pub struct Matches {
    match_count: usize,
    previews: Vec<Preview>,
}

#[derive(Debug)]
pub(super) struct ContentRule {
    allow_name: bool,
    negative: bool,
    regex: bool,
    require_all: bool,
    patterns: Vec<Regex>,
}

impl ContentRule {
    pub(super) fn compile(rule: &Rule, fold: &Fold) -> Result<Self, String> {
        let op = rule.op.as_str();
        let allow_name = rule.field == "name_or_content";
        let negative = matches!(op, "not_contains" | "not_regex");
        let regex = matches!(op, "regex" | "not_regex");
        if allow_name && negative {
            return Err("Use separate exclusions for name and content.".into());
        }
        let value = fold.with_text(&rule.value, regex, str::to_owned);
        if value.trim().is_empty() {
            return Err("Enter text to find in documents.".into());
        }
        let terms: Vec<&str> = match op {
            "regex" | "not_regex" | "contains" | "not_contains" => vec![&value],
            "words" | "contains_all" => value.split_whitespace().collect(),
            "contains_any" => value
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect(),
            _ => return Err("Unsupported document text operator.".into()),
        };
        if terms.is_empty() || terms.len() > 128 {
            return Err("Enter between 1 and 128 search terms.".into());
        }
        let mut patterns = vec![];
        for term in terms {
            // A phrase can wrap across lines in a PDF or span adjacent DOCX runs.
            let source = if regex {
                term.to_owned()
            } else if op == "words" {
                format!(r"\b{{start-half}}{}\b{{end-half}}", regex::escape(term))
            } else {
                let mut pattern = String::new();
                let mut space = false;
                for c in term.chars() {
                    if c.is_whitespace() {
                        if !space {
                            pattern.push_str(r"\s+");
                        }
                        space = true;
                    } else {
                        pattern.push_str(&regex::escape(&c.to_string()));
                        space = false;
                    }
                }
                pattern
            };
            let pattern = RegexBuilder::new(&source)
                .case_insensitive(regex && !fold.case_sensitive)
                .build()
                .map_err(|e| e.to_string())?;
            patterns.push(pattern);
        }
        Ok(Self {
            allow_name,
            negative,
            regex,
            require_all: matches!(op, "words" | "contains_all"),
            patterns,
        })
    }

    fn test(&self, text: &str) -> bool {
        if self.require_all {
            self.patterns.iter().all(|p| p.is_match(text))
        } else {
            self.patterns.iter().any(|p| p.is_match(text)) != self.negative
        }
    }
}

pub struct DocumentScan<'a> {
    pub matcher: &'a Matcher,
    cancel: &'a AtomicBool,
    processed: Option<HashSet<PathBuf>>,
    skipped: BTreeMap<&'static str, usize>,
}

impl<'a> DocumentScan<'a> {
    pub fn new(matcher: &'a Matcher, cancel: &'a AtomicBool, overlaps: bool) -> Self {
        Self {
            matcher,
            cancel,
            processed: overlaps.then(HashSet::new),
            skipped: BTreeMap::new(),
        }
    }

    pub fn warnings(&self) -> Vec<String> {
        self.skipped
            .iter()
            .map(|(reason, n)| format!("{n} {reason}"))
            .collect()
    }

    // None rejects the candidate. Some(None) is a hit without a positive
    // text span, e.g. a file matched by name, date or an exclusion alone.
    pub fn check(
        &mut self,
        path: &Path,
        meta: &Metadata,
        size: Option<u64>,
        prefiltered: bool,
    ) -> Option<Option<Box<Matches>>> {
        let m = self.matcher;
        if m.has_content() && m.any {
            let item = Candidate::WithMetadata(path, meta, size);
            if m.test(&m.path_rules, &item) || m.test(&m.metadata_rules, &item) {
                return Some(None);
            }
        } else {
            let accepted = if prefiltered {
                m.matches_after_path(path, meta, size)
            } else {
                m.matches_path(path, meta, size)
            };
            if !accepted {
                return None;
            }
            if !m.has_content() {
                return Some(None);
            }
        }

        let mut pending = Vec::new();
        for rule in &m.content_rules {
            if rule.allow_name
                && m.fold
                    .with_text(&Candidate::Path(path).name(), rule.regex, |name| {
                        rule.test(name)
                    })
            {
                if m.any {
                    return Some(None);
                }
            } else {
                pending.push(rule);
            }
        }
        if pending.is_empty() {
            return Some(None);
        }
        if !meta.is_file() {
            return None;
        }
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "txt" | "md" | "markdown" | "csv" | "tsv" | "docx" | "pdf"
        ) {
            return None;
        }
        if self
            .processed
            .as_mut()
            .is_some_and(|seen| !seen.insert(path.to_owned()))
        {
            return None;
        }
        // A failed parser must never count as a successful negative rule.
        let doc = std::panic::catch_unwind(|| Document::read(path, meta, &ext, self.cancel))
            .unwrap_or(Err("unreadable"));
        match doc {
            Ok(doc) => doc.evaluate(&pending, m, self.cancel),
            Err("cancelled") => None,
            Err(reason) => {
                let label = match reason {
                    "too large" => "over document limits",
                    "no text" => "without readable text",
                    "encrypted" => "encrypted documents",
                    "offline" => "offline documents",
                    _ => "unreadable documents",
                };
                *self.skipped.entry(label).or_default() += 1;
                None
            }
        }
    }
}

fn offline(_meta: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        _meta.st_flags() & 0x40000000 != 0 // SF_DATALESS
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // OFFLINE, RECALL_ON_OPEN and RECALL_ON_DATA_ACCESS
        _meta.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

struct Document {
    text: String,
    page_starts: Vec<usize>,
    docx: bool,
}

impl Document {
    fn read(
        path: &Path,
        meta: &Metadata,
        ext: &str,
        cancel: &AtomicBool,
    ) -> Result<Self, &'static str> {
        if offline(meta) {
            return Err("offline");
        }
        if meta.len() > MAX_FILE as u64 {
            return Err("too large");
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
        let mut file = options.open(path).map_err(|_| "unreadable")?;
        let actual = file.metadata().map_err(|_| "unreadable")?;
        if !actual.is_file() || offline(&actual) {
            return Err("unreadable");
        }
        let mut data = Vec::with_capacity(meta.len() as usize);
        let mut buffer = [0; 65536];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled");
            }
            let n = file.read(&mut buffer).map_err(|_| "unreadable")?;
            if n == 0 {
                break;
            }
            if data.len() + n > MAX_FILE {
                return Err("too large");
            }
            data.extend_from_slice(&buffer[..n]);
        }
        if ext == "pdf" {
            return Self::pdf(&data, cancel);
        }
        let text = crate::document::extract(&data, ext, cancel)?;
        Ok(Self {
            text,
            page_starts: vec![],
            docx: ext == "docx",
        })
    }

    fn pdf(data: &[u8], cancel: &AtomicBool) -> Result<Self, &'static str> {
        let options = lopdf::LoadOptions::with_max_decompressed_size(MAX_TEXT);
        let doc =
            lopdf::Document::load_mem_with_options(data, options).map_err(|_| "unreadable")?;
        if doc.is_encrypted() {
            return Err("encrypted");
        }
        let pages = doc.page_iter().take(2001).count();
        if pages > 2000 {
            return Err("too large");
        }
        let mut text = String::new();
        let mut page_starts = Vec::with_capacity(pages);
        for page in 1..=pages {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled");
            }
            let body = doc
                .extract_text_with_limit(&[page as u32], MAX_TEXT)
                .map_err(|_| "unreadable")?;
            if text.len() + body.len() + 1 > MAX_TEXT {
                return Err("too large");
            }
            page_starts.push(text.len());
            text.push_str(&body);
            text.push('\n');
        }
        if text.trim().is_empty() {
            return Err("no text");
        }
        Ok(Self {
            text,
            page_starts,
            docx: false,
        })
    }

    fn evaluate(
        &self,
        rules: &[&ContentRule],
        matcher: &Matcher,
        cancel: &AtomicBool,
    ) -> Option<Option<Box<Matches>>> {
        let mut matched = false;
        let mut result = Matches::default();
        // Literal rules share one normalized buffer. Regex rules fold accents
        // only and delegate case to the regex engine, just like filename rules.
        for regex in [false, true] {
            if !rules.iter().any(|rule| rule.regex == regex) {
                continue;
            }
            let fold = &matcher.fold;
            fold.with_text(&self.text, regex, |haystack| {
                let mut ranges = vec![];
                for rule in rules.iter().filter(|r| r.regex == regex) {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    if !rule.test(haystack) {
                        if !matcher.any {
                            return None;
                        }
                        continue;
                    }
                    matched = true;
                    if rule.negative {
                        continue;
                    }
                    for pattern in &rule.patterns {
                        for hit in pattern.find_iter(haystack) {
                            if cancel.load(Ordering::Relaxed) {
                                return None;
                            }
                            if hit.is_empty() {
                                continue;
                            }
                            result.match_count += 1;
                            if ranges.len() < MAX_PREVIEWS {
                                ranges.push(hit.range());
                            }
                        }
                    }
                }
                if !ranges.is_empty() {
                    ranges.sort_by_key(|r| r.start);
                    if self.text != haystack && (!self.text.is_ascii() || !haystack.is_ascii()) {
                        map_to_original(&self.text, &mut ranges, fold, regex);
                    }
                    for range in ranges {
                        if result.previews.len() == MAX_PREVIEWS {
                            break;
                        }
                        if self.text.get(range.clone()).is_some_and(|s| !s.is_empty()) {
                            result.previews.push(self.excerpt(range));
                        }
                    }
                }
                Some(())
            })?;
        }
        matched.then(|| (!result.previews.is_empty()).then(|| Box::new(result)))
    }

    fn excerpt(&self, range: Range<usize>) -> Preview {
        let prefix = &self.text[..range.start];
        let location = if self.page_starts.is_empty() {
            let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
            if self.docx {
                format!("Paragraph {line}")
            } else {
                format!("Line {line}")
            }
        } else {
            format!(
                "Page {}",
                self.page_starts.partition_point(|&i| i <= range.start)
            )
        };
        let start = prefix.char_indices().rev().nth(59).map_or(0, |(i, _)| i);
        let hit = &self.text[range.clone()];
        let end = hit.char_indices().nth(96).map_or(hit.len(), |(i, _)| i);
        let suffix = &self.text[range.end..];
        let stop = suffix
            .char_indices()
            .nth(72)
            .map_or(suffix.len(), |(i, _)| i);
        let mut before = prefix[start..].trim_start().to_owned();
        let mut hit = hit[..end].to_owned();
        let mut after = suffix[..stop].trim_end().to_owned();
        if start > 0 {
            before.insert(0, '…');
        }
        if end < range.len() {
            hit.push('…');
        }
        if stop < suffix.len() {
            after.push('…');
        }
        Preview {
            location,
            before,
            hit,
            after,
        }
    }
}

// Unicode casing and accent removal can both change byte length. Translate
// only the handful of displayed spans instead of allocating a map per byte.
fn map_to_original(text: &str, ranges: &mut [Range<usize>], fold: &Fold, regex: bool) {
    let mut targets = Vec::with_capacity(ranges.len() * 2);
    for (index, range) in ranges.iter().enumerate() {
        targets.push((range.start, false, index));
        targets.push((range.end, true, index));
    }
    targets.sort_unstable();
    let mut targets = targets.into_iter().peekable();
    let mut offset = 0;
    for (at, grapheme) in text.grapheme_indices(true) {
        let next = offset
            + if grapheme.is_ascii() && !(fold.turkish && grapheme == "I") {
                grapheme.len()
            } else {
                fold.with_text(grapheme, regex, str::len)
            };
        while let Some(&(position, end, index)) = targets.peek() {
            if position > next || (position == next && !end) {
                break;
            }
            if end {
                ranges[index].end = at + grapheme.len();
            } else {
                ranges[index].start = at;
            }
            targets.next();
        }
        if targets.peek().is_none() {
            break;
        }
        offset = next;
    }
}

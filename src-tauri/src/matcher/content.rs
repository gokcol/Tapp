//! Read a supported document at most once per search, after cheaper checks.
//! Only short original-text excerpts cross the webview boundary.
use super::{Candidate, Fold, Matcher};
pub(crate) mod local;
pub(crate) mod maintenance;
mod markup;
pub(crate) mod ocr;
mod office;
mod pdf;
pub(crate) mod semantic;
mod sheets;
use crate::search::{entry, FileEntry, Rule};
use rayon::prelude::*;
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

pub(super) fn supported(path: &Path, images: bool) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            images && ocr::image(ext)
                || [
                    "txt", "md", "markdown", "csv", "tsv", "docx", "pdf", "odt", "ods", "odp",
                    "xlsx", "xls", "xlsm", "pptx", "ppsx", "htm", "html", "xml",
                ]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

#[derive(Clone, Serialize, Debug)]
pub struct Preview {
    location: String,
    before: String,
    hit: String,
    after: String,
}

#[derive(Clone, Serialize, Debug, Default)]
pub struct Matches {
    #[serde(skip_serializing_if = "Option::is_none")]
    similarity: Option<f32>,
    match_count: usize,
    previews: Vec<Preview>,
}

#[derive(Debug)]
pub(super) struct ContentRule {
    pub(super) allow_name: bool,
    negative: bool,
    regex: bool,
    require_all: bool,
    patterns: Vec<Regex>,
    meaning: Option<semantic::Meaning>,
}

impl ContentRule {
    pub(super) fn compile(
        rule: &Rule,
        fold: &Fold,
        model_dir: Option<&Path>,
        prior: &[Self],
    ) -> Result<Self, String> {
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
        if op == "semantic" && !allow_name {
            let model_dir = model_dir.ok_or("Select a model in Index & OCR.")?;
            let meaning = semantic::Meaning::new(
                model_dir,
                &rule.value,
                prior.iter().find_map(|r| r.meaning.as_ref()),
            )?;
            return Ok(Self {
                allow_name,
                negative,
                regex,
                require_all: false,
                patterns: Vec::new(),
                meaning: Some(meaning),
            });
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
            meaning: None,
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

struct ReadTask<'a> {
    path: PathBuf,
    meta: Metadata,
    ext: String,
    rules: Vec<&'a ContentRule>,
}

impl ReadTask<'_> {
    fn read(
        &self,
        matcher: &Matcher,
        index: Option<&local::Index>,
        cancel: &AtomicBool,
    ) -> Result<(Option<FileEntry>, bool), &'static str> {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled");
        }
        // Never turn a failed document read into a successful exclusion.
        let (file, actual) = Document::open(&self.path, &self.meta)?;
        let index = index.filter(|_| !matcher.excluded_from_index(&self.path, false));
        let key = index.and_then(|i| local::stamp(&actual, &matcher.ocr).map(|s| (i, s)));
        let doc = match key.as_ref().map(|(i, s)| i.lookup(&self.path, s)) {
            Some(local::Lookup::Reject) => return Ok((None, false)),
            Some(local::Lookup::Found(doc)) => doc,
            _ if matcher.cached_only => return Ok((None, false)),
            _ => {
                let doc = std::panic::catch_unwind(|| {
                    Document::read(&file, &actual, &self.ext, &matcher.ocr, cancel)
                })
                .unwrap_or(Err("unreadable"))?;
                if let Some((i, s)) = key.as_ref() {
                    if !doc.locations.incomplete
                        && !cancel.load(Ordering::Relaxed)
                        && file
                            .metadata()
                            .ok()
                            .and_then(|m| local::stamp(&m, &matcher.ocr))
                            .as_ref()
                            == Some(s)
                    {
                        i.store(&self.path, s, &doc);
                    }
                }
                doc
            }
        };
        let mut passages = Vec::new();
        if let Some(meaning) = self.rules.iter().find_map(|rule| rule.meaning.as_ref()) {
            let cached = key
                .as_ref()
                .and_then(|(i, stamp)| i.passages(&self.path, stamp));
            passages = if let Some(bytes) = cached {
                bytes
            } else {
                let bytes = meaning.passages(&doc.text, cancel)?;
                if let Some((i, stamp)) = key.as_ref() {
                    i.save_passages(&self.path, stamp, &bytes);
                }
                bytes
            };
        }
        let row = doc
            .evaluate(&self.rules, matcher, cancel, &passages)
            .map(|evidence| {
                let mut row = entry(&self.path, &self.meta);
                row.matches = evidence;
                row
            });
        Ok((row, doc.locations.incomplete))
    }
}

pub struct DocumentScan<'a> {
    pool: Option<rayon::ThreadPool>,
    index: Option<local::Index>,
    requested: bool,
    batch: Vec<ReadTask<'a>>,
    first_read: bool,
    capacity: usize,
    pub matcher: &'a Matcher,
    cancel: &'a AtomicBool,
    processed: Option<HashSet<PathBuf>>,
    skipped: BTreeMap<&'static str, usize>,
}

impl<'a> DocumentScan<'a> {
    pub fn new(
        matcher: &'a Matcher,
        cancel: &'a AtomicBool,
        overlaps: bool,
        q: &crate::search::Query,
    ) -> Self {
        let limit = q.result_limit;
        let requested = q.local_index && matcher.has_content();
        let index = q
            .index_file
            .as_deref()
            .filter(|_| requested)
            .and_then(|p| local::Index::open(p, q));
        let workers = if matcher.has_content() {
            std::thread::available_parallelism()
                .map_or(2, usize::from)
                .min(q.policy.workers)
                .min(limit)
        } else {
            1
        };
        let pool = if workers > 1 {
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers)
                .build()
                .ok()
        } else {
            None
        };
        Self {
            matcher,
            cancel,
            capacity: if pool.is_some() {
                (workers * 2).min(limit)
            } else {
                1
            },
            pool,
            index,
            requested,
            batch: Vec::new(),
            first_read: true,
            processed: overlaps.then(HashSet::new),
            skipped: BTreeMap::new(),
        }
    }

    pub fn finish(&self, warnings: &mut Vec<String>) -> usize {
        if let Some(i) = &self.index {
            i.finish();
        }
        if self.requested
            && self
                .index
                .as_ref()
                .is_none_or(|i| i.failed.load(Ordering::Relaxed))
        {
            warnings.push(
                if self.matcher.cached_only {
                    "Index busy. Some documents may be missing."
                } else {
                    "Local index unavailable or full. Used direct reads."
                }
                .into(),
            );
        }
        self.index
            .as_ref()
            .map_or(0, |i| i.hits.load(Ordering::Relaxed))
    }

    pub fn warnings(&self) -> Vec<String> {
        self.skipped
            .iter()
            .map(|(reason, n)| format!("{n} {reason}"))
            .collect()
    }

    // Reject, accept without reading, or defer to one bounded document read.
    fn classify(
        &mut self,
        path: &Path,
        meta: &Metadata,
        size: Option<u64>,
        prefiltered: bool,
    ) -> Option<Option<ReadTask<'a>>> {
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
        if !meta.is_file() || !supported(path, !m.ocr.is_empty()) {
            return None;
        }
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if self
            .processed
            .as_mut()
            .is_some_and(|seen| !seen.insert(path.to_owned()))
        {
            return None;
        }
        Some(Some(ReadTask {
            path: path.to_owned(),
            meta: meta.clone(),
            ext,
            rules: pending,
        }))
    }

    pub fn visit(
        &mut self,
        path: &Path,
        meta: &Metadata,
        size: Option<u64>,
        prefiltered: bool,
        emit: &mut impl FnMut(Option<FileEntry>, &'static str) -> bool,
    ) -> bool {
        match self.classify(path, meta, size, prefiltered) {
            None => emit(None, "filesystem"),
            Some(None) => {
                // Preserve the discovery order even when name hits and
                // document hits are interleaved in a combined query.
                if !self.batch.is_empty() && !self.flush(emit) {
                    return false;
                }
                let mut row = entry(path, meta);
                if let Some(bytes) = size {
                    row.size = bytes;
                }
                emit(Some(row), "filesystem")
            }
            Some(Some(task)) => {
                // Keep large reads serial. Queue paths, never file buffers.
                let large = meta.len() > 1024 * 1024
                    || task.ext == "xls"
                    || (!self.matcher.ocr.is_empty()
                        && (task.ext == "pdf" || ocr::image(&task.ext)));
                if large && !self.flush(emit) {
                    return false;
                }
                self.batch.push(task);
                // A single early hit should not wait for the rest of the walk
                // to turn up more files in a supported format.
                if self.first_read || large || self.batch.len() >= self.capacity {
                    self.first_read = false;
                    self.flush(emit)
                } else {
                    true
                }
            }
        }
    }

    pub fn flush(
        &mut self,
        emit: &mut impl FnMut(Option<FileEntry>, &'static str) -> bool,
    ) -> bool {
        if self.batch.is_empty() {
            return true;
        }
        let read = |task: &ReadTask| task.read(self.matcher, self.index.as_ref(), self.cancel);
        let results: Vec<_> = match &self.pool {
            Some(pool) if self.batch.len() > 1 => {
                pool.install(|| self.batch.par_iter().map(read).collect())
            }
            _ => self.batch.iter().map(read).collect(),
        };
        self.batch.clear();
        for result in results {
            if self.cancel.load(Ordering::Relaxed) {
                return false;
            }
            let row = match result {
                Ok((row, incomplete)) => {
                    if incomplete {
                        *self.skipped.entry("PDFs with incomplete OCR").or_default() += 1;
                    }
                    row
                }
                Err("cancelled") => return false,
                Err(reason) => {
                    let label = match reason {
                        "too large" => "over document limits",
                        "no text" => "without readable text",
                        "encrypted" => "encrypted documents",
                        "missing OCR" => "missing OCR tools",
                        "OCR failed" => "failed OCR reads",
                        "offline" => "offline documents",
                        _ => "unreadable documents",
                    };
                    *self.skipped.entry(label).or_default() += 1;
                    None
                }
            };
            if !emit(row, "document scan") {
                return false;
            }
        }
        true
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Locations {
    page_starts: Vec<usize>,
    slides: bool,
    paragraphs: bool,
    image: bool,
    incomplete: bool,
    ocr_pages: Vec<usize>,
    sheets: Vec<String>,
    // UTF-8 offset, sheet index and zero-based row and column
    cells: Vec<[u32; 4]>,
}

struct Document {
    text: String,
    locations: Locations,
}

impl Document {
    fn empty() -> Self {
        Self {
            text: String::new(),
            locations: Locations::default(),
        }
    }

    fn finish(self) -> Result<Self, &'static str> {
        if self.text.len() > MAX_TEXT {
            return Err("too large");
        }
        if self.text.trim().is_empty() {
            return Err("no text");
        }
        Ok(self)
    }

    fn open(path: &Path, meta: &Metadata) -> Result<(std::fs::File, Metadata), &'static str> {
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
        let file = options.open(path).map_err(|_| "unreadable")?;
        let actual = file.metadata().map_err(|_| "unreadable")?;
        if !actual.is_file() || offline(&actual) {
            return Err("unreadable");
        }
        if actual.len() > MAX_FILE as u64 {
            return Err("too large");
        }
        Ok((file, actual))
    }
    fn read(
        mut file: &std::fs::File,
        meta: &Metadata,
        ext: &str,
        language: &str,
        cancel: &AtomicBool,
    ) -> Result<Self, &'static str> {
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
        match ext {
            "pdf" => return pdf::extract(&data, language, cancel),
            _ if ocr::image(ext) && !language.is_empty() => {
                return ocr::picture(&data, language, cancel)
            }
            "xlsx" | "xls" | "xlsm" => return sheets::excel(&data, ext, cancel),
            "odt" | "ods" | "odp" | "pptx" | "ppsx" => return office::extract(&data, ext, cancel),
            "htm" | "html" | "xml" => return markup::extract(&data, ext, cancel),
            _ => (),
        }
        let text = crate::document::extract(&data, ext, cancel)?;
        Ok(Self {
            text,
            locations: Locations {
                paragraphs: ext == "docx",
                ..Default::default()
            },
        })
    }

    fn evaluate(
        &self,
        rules: &[&ContentRule],
        matcher: &Matcher,
        cancel: &AtomicBool,
        passages: &[u8],
    ) -> Option<Option<Box<Matches>>> {
        let mut matched = false;
        let mut result = Matches::default();
        for rule in rules.iter().filter_map(|r| r.meaning.as_ref()) {
            if let Some((range, score)) = rule.best(passages, &self.text) {
                matched = true;
                result.match_count += 1;
                result.similarity = Some(result.similarity.unwrap_or_default().max(score));
                if result.previews.len() < MAX_PREVIEWS {
                    let mut preview = self.excerpt(range);
                    preview.location =
                        format!("Related · {} · {:.0}%", preview.location, score * 100.);
                    result.previews.push(preview);
                }
            } else if !matcher.any {
                return None;
            }
        }
        // Literal rules share one normalized buffer. Regex rules fold accents
        // only and delegate case to the regex engine, just like filename rules.
        for regex in [false, true] {
            if !rules
                .iter()
                .any(|rule| rule.regex == regex && rule.meaning.is_none())
            {
                continue;
            }
            let fold = &matcher.fold;
            fold.with_text(&self.text, regex, |haystack| {
                let mut ranges = vec![];
                for rule in rules
                    .iter()
                    .filter(|r| r.regex == regex && r.meaning.is_none())
                {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    if (rule.negative && self.locations.incomplete) || !rule.test(haystack) {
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
        let loc = &self.locations;
        let location = if loc.image {
            "Image · OCR".to_owned()
        } else if !loc.cells.is_empty() {
            let i = loc
                .cells
                .partition_point(|cell| cell[0] as usize <= range.start);
            let [_, sheet, row, col] = loc.cells[i.saturating_sub(1)];
            format!(
                "{} · {}{}",
                loc.sheets
                    .get(sheet as usize)
                    .map_or("Sheet", String::as_str),
                sheets::column(col),
                row.saturating_add(1)
            )
        } else if loc.page_starts.is_empty() {
            let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
            if loc.paragraphs {
                format!("Paragraph {line}")
            } else {
                format!("Line {line}")
            }
        } else {
            let page = loc.page_starts.partition_point(|&i| i <= range.start);
            let label = if loc.slides { "Slide" } else { "Page" };
            let method = if loc.ocr_pages.contains(&page) {
                " · OCR"
            } else {
                ""
            };
            format!("{label} {page}{method}")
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
    let mut advance = |at: usize, len: usize, folded_len: usize| {
        let next = offset + folded_len;
        while let Some(&(position, end, index)) = targets.peek() {
            if position > next || (position == next && !end) {
                break;
            }
            if end {
                ranges[index].end = at + len;
            } else {
                ranges[index].start = at;
            }
            targets.next();
        }
        offset = next;
        targets.peek().is_none()
    };
    // In normalized text without accent removal only casing can affect
    // offsets. Count bytes without allocating and folding every grapheme.
    if fold.diacritics_sensitive && super::is_nfc_quick(text.chars()) == super::IsNormalized::Yes {
        if regex || fold.case_sensitive {
            return;
        }
        for (at, c) in text.char_indices() {
            let len = match c {
                'I' if fold.turkish => 'ı'.len_utf8(),
                'İ' if fold.turkish => 1,
                _ if c.is_ascii() => 1,
                _ => c.to_lowercase().map(char::len_utf8).sum(),
            };
            if advance(at, c.len_utf8(), len) {
                break;
            }
        }
    } else {
        for (at, grapheme) in text.grapheme_indices(true) {
            let len = if grapheme.is_ascii() && !(fold.turkish && grapheme == "I") {
                grapheme.len()
            } else {
                fold.with_text(grapheme, regex, str::len)
            };
            if advance(at, grapheme.len(), len) {
                break;
            }
        }
    }
}

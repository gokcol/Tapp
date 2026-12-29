//! Open a supported document only after cheaper checks. Stream eligible text
//! queries, rewinding the same handle if complete decoding is required.
//! Only short original-text excerpts cross the webview boundary.
use super::{Candidate, Fold, Matcher};
mod archive;
pub(crate) mod discovery;
mod expression;
mod extras;
mod legacy;
pub(crate) mod local;
pub(crate) mod maintenance;
mod markup;
pub(crate) mod ocr;
mod office;
mod pdf;
pub(crate) mod semantic;
mod sheets;
mod stream;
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
// Search rows only display their first hit. The inspector requests a page
// explicitly (including offset zero), without increasing the per-row payload.
const MATCH_PAGE_SIZE: usize = 5;
const PREVIEW_BEFORE: usize = 60;
const PREVIEW_AFTER: usize = 72;

#[derive(Clone, Copy)]
struct PreviewWindow {
    skip: usize,
    remaining: usize,
    page_map: bool,
}

impl PreviewWindow {
    fn new(requested: Option<usize>) -> Self {
        Self {
            skip: requested.unwrap_or_default(),
            remaining: if requested.is_some() {
                MATCH_PAGE_SIZE
            } else {
                1
            },
            page_map: requested.is_some(),
        }
    }

    fn take(&mut self) -> bool {
        if self.skip > 0 {
            self.skip -= 1;
            return false;
        }
        if self.remaining == 0 {
            return false;
        }
        self.remaining -= 1;
        true
    }
}

const DOCUMENT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "csv", "tsv", "docx", "pdf", "odt", "ods", "odp", "xlsx", "xls",
    "xlsm", "pptx", "ppsx", "htm", "html", "xml", "zip", "doc", "ppt", "pps", "msg", "epub", "eml",
    "rtf", "json", "log", "rst",
];

pub(super) fn supported(path: &Path, images: bool) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            images && ocr::image(ext)
                || DOCUMENT_EXTENSIONS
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
    pub(crate) similarity: Option<f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    similar_text: bool,
    match_count: usize,
    previews: Vec<Preview>,
    // Only requested when inspecting a single document. Never include this
    // index on search result rows, which can number in the tens of thousands.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    page_hits: BTreeMap<usize, usize>,
}

impl Matches {
    fn push(&mut self, preview: Preview) {
        // Vec's first push would reserve four slots even for a single hit.
        if self.previews.is_empty() {
            self.previews.reserve_exact(1);
        }
        self.previews.push(preview);
    }
}

#[derive(Debug)]
pub(super) struct ContentRule {
    pub(super) allow_name: bool,
    negative: bool,
    regex: bool,
    require_all: bool,
    patterns: Vec<Regex>,
    // Upper bound on non-whitespace characters consumed by a literal hit.
    literal_width: Option<usize>,
    meaning: Option<semantic::Meaning>,
    expression: Option<expression::Expression>,
}

impl ContentRule {
    pub(super) fn compile(
        rule: &Rule,
        fold: &Fold,
        model_dir: Option<&Path>,
        model_choice: &str,
        policy: &local::policy::Policy,
        prior: &[Self],
    ) -> Result<Self, String> {
        let op = rule.op.as_str();
        let allow_name = rule.field == "name_or_content";
        let negative = matches!(op, "not_contains" | "not_regex");
        let regex = matches!(op, "regex" | "not_regex");
        if allow_name && negative {
            return Err("Use separate exclusions for name and content.".into());
        }
        if op == "expression" && !allow_name {
            return Ok(Self {
                allow_name,
                negative,
                regex,
                require_all: false,
                patterns: Vec::new(),
                literal_width: None,
                meaning: None,
                expression: Some(expression::Expression::compile(&rule.value, fold)?),
            });
        }
        let value = fold.with_text(&rule.value, regex, str::to_owned);
        if value.trim().is_empty() {
            return Err("Enter text to find in documents.".into());
        }
        if matches!(op, "semantic" | "smart") && !allow_name {
            let meaning = semantic::Meaning::topic(
                model_dir,
                &rule.value,
                prior.iter().find_map(|r| r.meaning.as_ref()),
                op == "smart",
                model_choice,
                policy,
            )?;
            return Ok(Self {
                allow_name,
                negative,
                regex,
                require_all: false,
                patterns: Vec::new(),
                literal_width: None,
                meaning: Some(meaning),
                expression: None,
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
            expression: None,
            negative,
            regex,
            require_all: matches!(op, "words" | "contains_all"),
            literal_width: matches!(op, "contains" | "not_contains").then_some(value.len()),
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

impl Matcher {
    pub(crate) fn use_reference(
        &mut self,
        q: &crate::search::Query,
        path: &Path,
        meta: &Metadata,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !supported(path, !q.ocr_language.is_empty()) || ext == "zip" {
            return Err("Select a single supported document to find related files.".into());
        }
        let (file, actual) =
            Document::open(path, meta).map_err(|reason| format!("Source document is {reason}."))?;
        if actual.len() != meta.len() || actual.modified().ok() != meta.modified().ok() {
            return Err("The source changed. Search again.".into());
        }
        // Only reuse the cache for an opted-in, non-excluded source. A Local
        // search never silently switches to extracting a missing document.
        let cached = q
            .index_file
            .as_deref()
            .filter(|_| q.local_index && !self.excluded_from_index(path, false))
            .and_then(|db| {
                let key = local::stamp(&actual, &self.ocr)?;
                let i = local::Index::open(db, q)?;
                match i.lookup(path, &key) {
                    local::Lookup::Found(doc) => Some(doc),
                    _ => None,
                }
            });
        let doc = match cached {
            Some(doc) => doc,
            None if self.cached_only => {
                return Err(
                    "This document is missing from the local cache. Use Hybrid to read it.".into(),
                )
            }
            None => std::panic::catch_unwind(|| {
                Document::read(&file, &actual, &ext, &q.ocr_language, cancel)
            })
            .unwrap_or(Err("unreadable"))
            .map_err(|e| format!("Cannot compare the selected document ({e})."))?,
        };
        let meaning = semantic::Meaning::related(
            q.index_file.as_deref().and_then(Path::parent),
            &doc.text,
            &q.model,
            &q.policy,
            cancel,
        )?;
        self.content_rules.push(ContentRule {
            allow_name: false,
            negative: false,
            regex: false,
            require_all: false,
            patterns: Vec::new(),
            literal_width: None,
            meaning: Some(meaning),
            expression: None,
        });
        Ok(())
    }

    pub(crate) fn keyword_fallback(&self) -> bool {
        let mut queries = self
            .content_rules
            .iter()
            .filter_map(|r| r.meaning.as_ref())
            .peekable();
        queries.peek().is_some() && !queries.any(|m| m.uses_vectors())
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
        offset: Option<usize>,
    ) -> Result<(Option<FileEntry>, bool), &'static str> {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled");
        }
        // Never turn a failed document read into a successful exclusion.
        let (file, actual) = Document::open(&self.path, &self.meta)?;
        let index = index.filter(|i| {
            i.allows_document(&self.path) && !matcher.excluded_from_index(&self.path, false)
        });
        let key = index.and_then(|i| local::stamp(&actual, &matcher.ocr).map(|s| (i, s)));
        let doc = match key.as_ref().map(|(i, s)| i.lookup(&self.path, s)) {
            Some(local::Lookup::Reject) => return Ok((None, false)),
            Some(local::Lookup::Found(doc)) => doc,
            _ if matcher.cached_only => return Err("missing cached text"),
            _ => {
                // Only cacheable misses require the full text for storage.
                let cache = key.as_ref().is_some_and(|(i, _)| i.writable());
                if stream::eligible(&self.ext, actual.len(), &self.rules, cache) {
                    match stream::search(&file, self.rules[0], &matcher.fold, offset, cancel)? {
                        stream::Outcome::Miss => return Ok((None, false)),
                        stream::Outcome::Hit(matches) => {
                            let mut row = entry(&self.path, &self.meta);
                            row.matches = matches;
                            return Ok((Some(row), false));
                        }
                        stream::Outcome::Fallback => (),
                    }
                }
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
        if let Some(meaning) = self
            .rules
            .iter()
            .filter_map(|rule| rule.meaning.as_ref())
            .find(|m| m.uses_vectors())
            .filter(|_| doc.locations.members.is_empty())
        {
            let cached = key
                .as_ref()
                .and_then(|(i, stamp)| i.passages(&self.path, stamp));
            passages = if let Some(bytes) = cached {
                bytes
            } else {
                match meaning.passages(&doc.text, cancel) {
                    Ok(bytes) => {
                        if let Some((i, stamp)) = key.as_ref() {
                            i.save_passages(&self.path, stamp, &bytes);
                        }
                        bytes
                    }
                    // Keep lexical and document comparison results available
                    // even when a large file exceeds the vector limit.
                    Err("too large") if meaning.can_compare_text() => Vec::new(),
                    Err(reason) => return Err(reason),
                }
            };
        }
        let row = doc
            .evaluate(&self.rules, matcher, cancel, &passages, offset)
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
    workers: usize,
    pressure: crate::resources::Pressure,
    index: Option<local::Index>,
    requested: bool,
    limited_coverage: bool,
    batch: Vec<ReadTask<'a>>,
    first_read: bool,
    capacity: usize,
    pub matcher: &'a Matcher,
    reference: Option<PathBuf>,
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
        let limit = if q.ranked_limit() {
            usize::MAX
        } else {
            q.result_limit
        };
        let scope = if q.local_index && matcher.has_content() {
            q.policy.document_scope()
        } else {
            local::scope::Scope::Off
        };
        let limited_coverage = matcher.cached_only
            && matcher.has_content()
            && q.roots
                .iter()
                .any(|root| !scope.allows_document(Path::new(root)));
        let requested = scope.intersects(&q.roots);
        let index = q
            .index_file
            .as_deref()
            .filter(|_| requested)
            .and_then(|p| local::Index::open_scoped(p, q, scope));
        let workers = if matcher.has_content() {
            std::thread::available_parallelism()
                .map_or(2, usize::from)
                .min(q.policy.workers)
                .min(limit)
        } else {
            1
        };
        Self {
            matcher,
            cancel,
            capacity: if workers > 1 {
                (workers * 2).min(limit)
            } else {
                1
            },
            pool: None,
            workers,
            pressure: Default::default(),
            index,
            requested,
            limited_coverage,
            batch: Vec::new(),
            first_read: true,
            reference: q.related.as_ref().map(|seed| PathBuf::from(&seed.path)),
            processed: (overlaps && !q.ranked_limit()).then(HashSet::new),
            skipped: BTreeMap::new(),
        }
    }

    pub fn finish(&self, warnings: &mut Vec<String>) -> usize {
        if self.limited_coverage {
            warnings.push(if self.requested {
                "Local searches cached text only in selected locations. Use Hybrid for full coverage."
            } else {
                "No document cache covers these folders. Use Hybrid to search file contents."
            }.into());
        }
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
        if self
            .index
            .as_ref()
            .is_some_and(|i| i.full.load(Ordering::Relaxed))
        {
            warnings.push(if self.matcher.cached_only {
                "Document cache full. Local text results may be incomplete. Use Hybrid or increase storage."
            } else {
                "Document cache full. New text was searched directly."
            }.into());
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

    pub(crate) fn match_page(
        &mut self,
        path: &Path,
        meta: &Metadata,
        offset: usize,
    ) -> Option<Box<Matches>> {
        let task = self.classify(path, meta, None, false)??;
        task.read(self.matcher, self.index.as_ref(), self.cancel, Some(offset))
            .ok()?
            .0?
            .matches
    }

    // Reject, accept without reading, or defer to one bounded document read.
    fn classify(
        &mut self,
        path: &Path,
        meta: &Metadata,
        size: Option<u64>,
        prefiltered: bool,
    ) -> Option<Option<ReadTask<'a>>> {
        if self.reference.as_deref() == Some(path) {
            return None;
        }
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
        // A name alternative may have matched above. Never open a document
        // outside the selected locations to satisfy a Local content rule.
        if m.cached_only && self.index.as_ref().is_none_or(|i| !i.allows_document(path)) {
            self.limited_coverage = true;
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
                    || matches!(
                        task.ext.as_str(),
                        "xls" | "zip" | "epub" | "ppt" | "pps" | "doc" | "msg"
                    )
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

    // Build readers only for a parallel batch. A pressure warning switches
    // the next batch to serial reads and drops the workers' private scratch
    // space. Recreate them on demand once memory pressure subsides.
    fn adapt_readers(&mut self, high: bool) {
        if high {
            self.pool = None;
        } else if self.pool.is_none() && self.workers > 1 {
            self.pool = rayon::ThreadPoolBuilder::new()
                .num_threads(self.workers)
                .build()
                .ok();
            if self.pool.is_none() {
                self.capacity = 1;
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
        if self.batch.len() > 1 || self.pool.is_some() {
            self.adapt_readers(self.pressure.high());
        }
        let read =
            |task: &ReadTask| task.read(self.matcher, self.index.as_ref(), self.cancel, None);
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
                        *self.skipped.entry("partially read documents").or_default() += 1;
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
                        "missing cached text" => {
                            "documents missing cached text. Use Hybrid to read them."
                        }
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    members: Vec<archive::Member>,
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
    fn section(&self) -> Section<'_> {
        Section {
            text: &self.text,
            locations: &self.locations,
        }
    }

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
        if meta.len() > MAX_FILE as u64 {
            return Err("too large");
        }
        let (file, actual) = Self::open_regular(path, meta)?;
        if actual.len() > MAX_FILE as u64 {
            return Err("too large");
        }
        Ok((file, actual))
    }

    fn open_regular(
        path: &Path,
        meta: &Metadata,
    ) -> Result<(std::fs::File, Metadata), &'static str> {
        if !meta.is_file() || offline(meta) {
            return Err("offline");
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
        if crate::document::plain_text(ext) {
            return Self {
                text: crate::document::into_text(data, cancel)?,
                locations: Locations::default(),
            }
            .finish();
        }
        Self::decode(&data, ext, language, cancel)
    }

    fn decode(
        data: &[u8],
        ext: &str,
        language: &str,
        cancel: &AtomicBool,
    ) -> Result<Self, &'static str> {
        crate::document::check(cancel)?;
        match ext {
            "zip" => return archive::extract(data, cancel),
            "doc" if data.starts_with(br"{\rtf") => return extras::extract(data, "rtf", cancel),
            "doc" | "ppt" | "pps" | "msg" => return legacy::extract(data, ext, cancel),
            "eml" | "epub" | "rtf" => return extras::extract(data, ext, cancel),
            "pdf" => return pdf::extract(data, language, cancel),
            _ if ocr::image(ext) && !language.is_empty() => {
                return ocr::picture(data, language, cancel)
            }
            "xlsx" | "xls" | "xlsm" => return sheets::excel(data, ext, cancel),
            "odt" | "ods" | "odp" | "pptx" | "ppsx" => return office::extract(data, ext, cancel),
            "htm" | "html" | "xml" => return markup::extract(data, ext, cancel),
            _ => (),
        }
        let text = crate::document::extract(data, ext, cancel)?;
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
        requested: Option<usize>,
    ) -> Option<Option<Box<Matches>>> {
        let mut window = PreviewWindow::new(requested);
        if self.locations.members.is_empty() {
            return self
                .section()
                .evaluate(rules, matcher, cancel, passages, &mut window);
        }
        window.page_map = false;
        // Every member is its own document. Neither phrases nor AND/NEAR
        // expressions can span unrelated files inside the same archive.
        let mut combined = Matches::default();
        let mut matched = false;
        for member in &self.locations.members {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let text = self.text.get(member.start..member.end)?;
            let section = Section {
                text,
                locations: &member.locations,
            };
            let vectors = match rules
                .iter()
                .filter_map(|r| r.meaning.as_ref())
                .find(|m| m.uses_vectors())
            {
                Some(meaning) => match meaning.passages(text, cancel) {
                    Ok(bytes) => bytes,
                    Err("too large") if meaning.can_compare_text() => Vec::new(),
                    Err("cancelled") => return None,
                    Err(_) => continue,
                },
                None => Vec::new(),
            };
            // Hits from a member that fails another rule don't consume any
            // part of the requested page, even when the page spans members.
            let mut next_window = window;
            if let Some(hits) = section.evaluate(rules, matcher, cancel, &vectors, &mut next_window)
            {
                window = next_window;
                matched = true;
                if let Some(hits) = hits {
                    combined.match_count += hits.match_count;
                    combined.similar_text |= hits.similar_text;
                    if let Some(s) = hits.similarity {
                        combined.similarity =
                            Some(combined.similarity.map_or(s, |prev| prev.max(s)));
                    }
                    for mut hit in hits.previews {
                        hit.location = format!("{} · {}", member.name, hit.location);
                        combined.push(hit);
                    }
                }
            }
        }
        matched.then(|| (combined.match_count != 0).then(|| Box::new(combined)))
    }
}

struct Section<'a> {
    text: &'a str,
    locations: &'a Locations,
}

impl Section<'_> {
    fn evaluate(
        &self,
        rules: &[&ContentRule],
        matcher: &Matcher,
        cancel: &AtomicBool,
        passages: &[u8],
        window: &mut PreviewWindow,
    ) -> Option<Option<Box<Matches>>> {
        let mut matched = false;
        let mut result = Matches::default();
        for rule in rules.iter().filter_map(|r| r.meaning.as_ref()) {
            if let Some(semantic::Hit {
                range,
                score,
                reason,
                similar,
            }) = rule.rank(passages, self.text, cancel)
            {
                result.similar_text |= similar;
                matched = true;
                result.match_count += 1;
                result.similarity = Some(result.similarity.unwrap_or_default().max(score));
                if window.take() {
                    let mut preview = self.excerpt(range);
                    preview.location =
                        format!("{reason} · {} · {:.0}%", preview.location, score * 100.);
                    result.push(preview);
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
            fold.with_text(self.text, regex, |haystack| {
                let mut ranges = [const { 0..0 }; MATCH_PAGE_SIZE];
                let mut recorded = 0;
                let mut number = result.match_count;
                let mut starts = Vec::new();
                if window.page_map && self.locations.page_starts.len() > 1 {
                    // Convert only page boundaries, in one pass even when
                    // folding changes byte offsets in a multilingual PDF.
                    let mut last = 0;
                    let mut pos = 0;
                    let unchanged = self.text.is_ascii() && !fold.turkish;
                    for &at in &self.locations.page_starts {
                        if cancel.load(Ordering::Relaxed) {
                            return None;
                        }
                        let part = self.text.get(last..at)?;
                        pos += if unchanged {
                            part.len()
                        } else {
                            fold.with_text(part, regex, str::len)
                        };
                        starts.push(pos);
                        last = at;
                    }
                }
                let mut record = |span: Range<usize>| {
                    if !starts.is_empty() {
                        let page = starts.partition_point(|&at| at <= span.start);
                        result.page_hits.entry(page).or_insert(number);
                    }
                    number += 1;
                    if window.take() {
                        ranges[recorded] = span;
                        recorded += 1;
                    }
                };
                for rule in rules
                    .iter()
                    .filter(|r| r.regex == regex && r.meaning.is_none())
                {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    if let Some(expression) = &rule.expression {
                        if let Some(count) = expression.visit(
                            haystack,
                            cancel,
                            self.locations.incomplete,
                            &mut record,
                        ) {
                            result.match_count += count;
                            matched = true;
                        } else if !matcher.any {
                            return None;
                        }
                        continue;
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
                            record(hit.range());
                        }
                    }
                }
                if recorded > 0 {
                    let ranges = &mut ranges[..recorded];
                    if self.text != haystack && (!self.text.is_ascii() || !haystack.is_ascii()) {
                        map_to_original(self.text, ranges, fold, regex);
                    }
                    for range in ranges {
                        if self.text.get(range.clone()).is_some_and(|s| !s.is_empty()) {
                            result.push(self.excerpt(range.clone()));
                        }
                    }
                }
                Some(())
            })?;
        }
        matched.then(|| (result.match_count > 0).then(|| Box::new(result)))
    }

    fn location(&self, offset: usize, line: impl FnOnce() -> usize) -> String {
        let loc = self.locations;
        if loc.image {
            "Image · OCR".to_owned()
        } else if !loc.cells.is_empty() {
            let i = loc.cells.partition_point(|cell| cell[0] as usize <= offset);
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
            let line = line();
            if loc.paragraphs {
                format!("Paragraph {line}")
            } else {
                format!("Line {line}")
            }
        } else {
            let page = loc.page_starts.partition_point(|&i| i <= offset);
            let label = if loc.slides { "Slide" } else { "Page" };
            let method = if loc.ocr_pages.contains(&page) {
                " · OCR"
            } else {
                ""
            };
            loc.labels
                .get(page.saturating_sub(1))
                .cloned()
                .unwrap_or_else(|| format!("{label} {page}{method}"))
        }
    }

    fn excerpt(&self, range: Range<usize>) -> Preview {
        self.excerpt_with_lines(range, 0)
    }

    fn excerpt_with_lines(&self, range: Range<usize>, lines_before: usize) -> Preview {
        let prefix = &self.text[..range.start];
        let location = self.location(range.start, || {
            lines_before + prefix.bytes().filter(|&b| b == b'\n').count() + 1
        });
        let start = prefix
            .char_indices()
            .rev()
            .nth(PREVIEW_BEFORE - 1)
            .map_or(0, |(i, _)| i);
        let hit = &self.text[range.clone()];
        let end = hit.char_indices().nth(96).map_or(hit.len(), |(i, _)| i);
        let suffix = &self.text[range.end..];
        let stop = suffix
            .char_indices()
            .nth(PREVIEW_AFTER)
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

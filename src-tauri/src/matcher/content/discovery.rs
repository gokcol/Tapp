//! On-demand exploration of explicit result rows. Only short source excerpts
//! and indices into the selection leave the native process.
mod compare;
mod duplicates;
mod extract;
#[cfg(test)]
mod tests;

use super::{local, supported, Document, Section, MAX_FILE};
use crate::{
    document::check,
    search::{self, Query},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{File, Metadata},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Passage<'a> {
    pub text: &'a str,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Default, Debug)]
pub(super) struct Insights {
    pub summary: Vec<Span>,
    pub dates: Vec<Span>,
    pub organizations: Vec<Span>,
    pub keywords: Vec<Span>,
}

#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Operation {
    Summary,
    Ask,
    Compare,
    Duplicates,
    Exact,
}

#[derive(Serialize)]
struct Citation {
    file: usize,
    location: String,
    text: String,
}

#[derive(Serialize)]
struct Brief {
    file: usize,
    summary: Vec<Citation>,
    dates: Vec<Citation>,
    organizations: Vec<Citation>,
    keywords: Vec<Citation>,
}

#[derive(Serialize)]
struct Comparison {
    added: usize,
    removed: usize,
    changed: usize,
    truncated: bool,
    changes: Vec<(Option<Citation>, Option<Citation>)>,
}

#[derive(Default, Serialize)]
pub(crate) struct Report {
    documents: Vec<Brief>,
    answers: Vec<Citation>,
    comparison: Option<Comparison>,
    groups: Vec<duplicates::Group>,
    warnings: Vec<(usize, &'static str)>,
    warning_count: usize,
    checked: usize,
}

impl Report {
    fn warn(&mut self, file: usize, reason: &'static str) {
        self.warning_count += 1;
        if self.warnings.len() < 20 {
            self.warnings.push((file, reason));
        }
    }
}

// Source offsets are global UTF-8 byte positions. Each passage belongs to a
// single member, page/slide, spreadsheet cell and line.
struct Source<'a> {
    file: usize,
    doc: &'a Document,
    lines: std::cell::OnceCell<Vec<usize>>,
}

impl<'a> Source<'a> {
    fn new(file: usize, doc: &'a Document) -> Self {
        Self {
            file,
            doc,
            lines: Default::default(),
        }
    }

    fn section(&self, at: usize) -> Option<(usize, Section<'a>, Option<&'a str>)> {
        let members = &self.doc.locations.members;
        if members.is_empty() {
            return Some((0, self.doc.section(), None));
        }
        let m = members.get(members.partition_point(|m| m.end <= at))?;
        Some((
            m.start,
            Section {
                text: self.doc.text.get(m.start..m.end)?,
                locations: &m.locations,
            },
            Some(&m.name),
        ))
    }

    fn passages(&self, cancel: &'a AtomicBool) -> impl Iterator<Item = Passage<'a>> + '_ {
        let mut cursor = 0;
        std::iter::from_fn(move || {
            while cursor < self.doc.text.len() && !cancel.load(Ordering::Relaxed) {
                let (base, section, _) = self.section(cursor)?;
                let start = cursor.max(base) - base;
                let pages = &section.locations.page_starts;
                let cells = &section.locations.cells;
                let mut end = section.text.len().min(start + 4096);
                if let Some(next) = pages.get(pages.partition_point(|&p| p <= start)) {
                    end = end.min(*next);
                }
                if let Some(next) = cells.get(cells.partition_point(|c| c[0] as usize <= start)) {
                    end = end.min(next[0] as usize);
                }
                let chunk = section
                    .text
                    .get(start..section.text.floor_char_boundary(end))?;
                if chunk.is_empty() {
                    return None;
                }
                let mut line = chunk.split_inclusive('\n').next()?;
                if end == start + 4096 && end < section.text.len() && line.len() == chunk.len() {
                    if let Some(split) = line.rfind(char::is_whitespace).filter(|i| *i >= 2048) {
                        line = &line[..split];
                    }
                }
                cursor = base + start + line.len();
                let text = line.trim();
                if !text.is_empty() {
                    return Some(Passage {
                        text,
                        offset: base + start + line.len() - line.trim_start().len(),
                    });
                }
            }
            None
        })
    }

    // Sparse newline counts keep late citations in a 16 MiB document cheap,
    // even for a file with millions of lines. At most 16 KiB of counters.
    fn newlines(&self, offset: usize) -> usize {
        const STEP: usize = 8192;
        let bytes = self.doc.text.as_bytes();
        let count = |s: &[u8]| s.iter().filter(|&&b| b == b'\n').count();
        if offset < STEP {
            return count(&bytes[..offset]);
        }
        let lines = self.lines.get_or_init(|| {
            let mut lines = vec![0];
            for chunk in bytes.as_chunks::<STEP>().0 {
                lines.push(lines.last().unwrap() + count(chunk));
            }
            lines
        });
        lines[offset / STEP] + count(&bytes[offset / STEP * STEP..offset])
    }

    fn cite(&self, span: Span) -> Citation {
        let (base, section, name) = self.section(span.start).expect("valid passage");
        let mark = section.location(span.start - base, || {
            self.newlines(span.start) - self.newlines(base) + 1
        });
        let mut location = match name {
            Some(member) => format!("{member} · {mark}"),
            None => mark,
        };
        if location.len() > 1024 {
            location = format!(
                "{}…{}",
                &location[..location.floor_char_boundary(480)],
                &location[location.ceil_char_boundary(location.len() - 480)..]
            );
        }
        Citation {
            file: self.file,
            location,
            text: self.doc.text[span.start..span.end].to_owned(),
        }
    }

    fn summary(&self, cancel: &'a AtomicBool) -> Result<Brief, String> {
        let insights = extract::analyze(self.passages(cancel), cancel)?;
        let cite = |v: Vec<Span>| v.into_iter().map(|s| self.cite(s)).collect();
        Ok(Brief {
            file: self.file,
            summary: cite(insights.summary),
            dates: cite(insights.dates),
            organizations: cite(insights.organizations),
            keywords: cite(insights.keywords),
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Target {
    path: String,
    size: u64,
    modified: u64,
}

impl Target {
    fn matches(&self, meta: &Metadata) -> bool {
        meta.is_file()
            && meta.len() == self.size
            && meta.modified().map(search::millis).unwrap_or(0) == self.modified
    }
}

fn document(
    path: &Path,
    file: &File,
    meta: &Metadata,
    q: &Query,
    cache: Option<&local::Index>,
    cancel: &AtomicBool,
) -> Result<Document, &'static str> {
    if !supported(path, !q.ocr_language.is_empty()) {
        return Err("Unsupported format or OCR disabled.");
    }
    if meta.len() > MAX_FILE as u64 {
        return Err("Over the 32 MiB document limit.");
    }
    if let Some(index) = cache {
        if let Some(stamp) = local::stamp(meta, &q.ocr_language) {
            if let local::Lookup::Found(doc) = index.lookup(path, &stamp) {
                return Ok(doc);
            }
        }
    }
    if q.mode == "local" {
        return Err("Text missing from cache. Run a Hybrid search to read this file.");
    }
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    std::panic::catch_unwind(|| Document::read(file, meta, &ext, &q.ocr_language, cancel))
        .unwrap_or(Err("unreadable document"))
}

const STALE: &str = "File changed or unavailable. Run the search again.";

pub(crate) fn run(
    mut q: Query,
    files: Vec<Target>,
    operation: Operation,
    question: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize),
) -> Result<Report, String> {
    use Operation::*;
    check(cancel)?;
    let n = files.len();
    let valid = match operation {
        Summary | Ask => (1..=12).contains(&n),
        Compare => n == 2,
        Duplicates => (2..=256).contains(&n),
        Exact => (2..=50_000).contains(&n),
    };
    if !valid || files.iter().map(|f| f.path.len()).sum::<usize>() > 32 * 1024 * 1024 {
        return Err("Choose a valid number of files for this operation.".into());
    }
    if operation == Ask && (question.trim().is_empty() || question.chars().take(501).count() > 500)
    {
        return Err("Enter a question of up to 500 characters.".into());
    }
    // Preserve the search scope and policy without reloading ranking models,
    // matching against the original query, or recursively enumerating folders.
    q.rules.clear();
    q.any = false;
    q.live_preview = false;
    q.related = None;
    q.within = Some(Vec::new());
    q.calculate_folder_sizes = false;
    if q.mode != "local" {
        q.mode = "thorough".to_owned();
    }
    let matcher = search::prepare(&q, cancel)?;
    let cache = q
        .index_file
        .as_deref()
        .filter(|p| q.local_index && operation != Exact && p.is_file())
        .and_then(|p| local::Index::open(p, &q));
    let mut report = Report::default();
    let mut seen = HashSet::new();
    let mut parents = HashMap::new();
    let mut pair = Vec::new();
    let mut answers = Vec::new();
    let mut detector = matches!(operation, Duplicates | Exact)
        .then(|| duplicates::Detector::new(&files.iter().map(|f| f.size).collect::<Vec<_>>()));

    for (i, target) in files.iter().enumerate() {
        check(cancel)?;
        progress(i, n);
        let path = Path::new(&target.path);
        if !seen.insert(path) {
            return Err("Select each file only once.".into());
        }
        let hash = detector.as_ref().is_some_and(|d| d.needs_hash(target.size));
        // Parent directories may have been replaced between reads. Reuse
        // cached visibility only when skipping unique sizes without opening.
        if operation != Exact || hash {
            parents.clear();
            if q.roots
                .iter()
                .map(Path::new)
                .any(|r| path.starts_with(r) && r.is_symlink())
            {
                report.warn(i, STALE);
                continue;
            }
        }
        let Some(meta) =
            search::result_metadata(&q, path, &matcher, &mut parents).filter(|m| target.matches(m))
        else {
            report.warn(i, STALE);
            continue;
        };
        if operation == Exact && !hash {
            report.checked += 1;
            continue;
        }
        let Ok((file, actual)) = Document::open_regular(path, &meta) else {
            report.warn(i, "File is offline or unreadable.");
            continue;
        };
        if !target.matches(&actual) || actual.modified().ok() != meta.modified().ok() {
            report.warn(i, STALE);
            continue;
        }
        let doc = if operation == Exact {
            None
        } else {
            let cache = cache.as_ref().filter(|index| {
                index.allows_document(path) && !matcher.excluded_from_index(path, false)
            });
            match document(path, &file, &actual, &q, cache, cancel) {
                Ok(doc) => {
                    if doc.locations.incomplete {
                        report.warn(i, "Some content could not be read.");
                    }
                    Some(doc)
                }
                Err(reason) => {
                    check(cancel)?;
                    report.warn(i, reason);
                    if operation != Duplicates {
                        continue;
                    }
                    None
                }
            }
        };
        if let Some(d) = &mut detector {
            if d.add(
                i,
                hash.then_some(&file),
                doc.as_ref().map(|d| d.text.as_str()),
                cancel,
            )
            .is_err()
            {
                check(cancel)?;
                report.warn(i, "Could not verify this file.");
                continue;
            }
        }
        // Also check the path so a replacement during the read cannot be
        // presented as evidence for a different document.
        let current =
            search::result_metadata(&q, path, &matcher, &mut HashMap::new()).ok_or(STALE)?;
        if !target.matches(&current)
            || current.modified().ok() != actual.modified().ok()
            || local::stamp(&current, "") != local::stamp(&actual, "")
        {
            return Err(STALE.into());
        }
        report.checked += 1;
        if let Some(doc) = doc {
            let source = Source::new(i, &doc);
            match operation {
                Summary => report.documents.push(source.summary(cancel)?),
                Ask => {
                    for (span, score) in extract::answer(source.passages(cancel), question, cancel)?
                    {
                        answers.push((score, source.cite(span)));
                    }
                }
                Compare => pair.push(doc),
                _ => {}
            }
        }
    }
    check(cancel)?;
    if let Some(detector) = detector {
        report.groups = detector.finish(cancel)?;
    }
    if let [before, after] = pair.as_slice() {
        let left = Source::new(0, before);
        let right = Source::new(1, after);
        let diff = compare::compare(left.passages(cancel), right.passages(cancel), cancel)?;
        report.comparison = Some(Comparison {
            added: diff.added,
            removed: diff.removed,
            changed: diff.changed,
            truncated: diff.truncated,
            changes: diff
                .changes
                .into_iter()
                .map(|(a, b)| (a.map(|s| left.cite(s)), b.map(|s| right.cite(s))))
                .collect(),
        });
    }
    answers.sort_by(|a, b| b.0.total_cmp(&a.0));
    report.answers = answers.into_iter().map(|(_, citation)| citation).collect();
    check(cancel)?;
    progress(n, n);
    Ok(report)
}

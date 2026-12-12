//! Align sentences in reading order. Keep a bounded lookahead on each side
//! rather than building a document-sized edit matrix or copying either text.
use super::{Passage, Span};
use std::{
    collections::{HashMap, VecDeque},
    hash::{Hash, Hasher},
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

const LOOKAHEAD: usize = 2048;
const MAX_CHANGES: usize = 80;
const EXCERPT: usize = 440;

#[derive(Default)]
pub(super) struct Diff {
    pub changes: Vec<(Option<Span>, Option<Span>)>,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub truncated: bool,
}

// Hash the same words that equality checks. Never rely on a digest alone.
#[derive(Clone, Copy, Eq)]
struct Key<'a>(&'a str);

impl PartialEq for Key<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || self.0.split_whitespace().eq(other.0.split_whitespace())
    }
}

impl Hash for Key<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for word in self.0.split_whitespace() {
            word.hash(state);
        }
    }
}

struct Side<'a, I> {
    source: I,
    pending: VecDeque<Passage<'a>>,
}

impl<'a, I: Iterator<Item = Passage<'a>>> Side<'a, I> {
    fn at(&mut self, index: usize) -> Option<Key<'a>> {
        while self.pending.len() <= index {
            self.pending.push_back(self.source.next()?);
        }
        Some(Key(self.pending[index].text))
    }

    // A PDF may wrap unchanged text at a different column. Only skip
    // complete passages when the entire sequence of words matches.
    fn words(&mut self) -> impl Iterator<Item = (&'a str, usize, bool)> + '_ {
        (0..16)
            .map_while(|i| self.at(i).map(|p| p.0))
            .enumerate()
            .flat_map(|(i, text)| {
                let mut words = text.split_whitespace().peekable();
                std::iter::from_fn(move || {
                    let word = words.next()?;
                    Some((word, i + 1, words.peek().is_none()))
                })
            })
    }

    fn reflowed(&mut self, other: &mut Side<'a, impl Iterator<Item = Passage<'a>>>) -> bool {
        let matched = self
            .words()
            .zip(other.words())
            .take_while(|(left, right)| left.0 == right.0)
            .find(|(left, right)| left.2 && right.2);
        if let Some(((_, n, _), (_, m, _))) = matched {
            self.pending.drain(..n);
            other.pending.drain(..m);
            return true;
        }
        false
    }

    // When a changed sentence sits next to an insertion, pair it with
    // the closest wording, keeping both sides in their original order.
    fn skip_before(&self, other: &str, spare: usize) -> usize {
        if spare == 0 {
            return 0;
        }
        let mut best = (0, 0);
        for (i, p) in self.pending.iter().take(1 + spare.min(8)).enumerate() {
            let prefix = p
                .text
                .chars()
                .zip(other.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = p
                .text
                .chars()
                .rev()
                .zip(other.chars().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let score = prefix + suffix;
            if score > best.0 {
                best = (score, i);
            }
        }
        best.1
    }
}

fn sentences<'a: 'c, 'c>(
    passages: impl Iterator<Item = Passage<'a>> + 'c,
    cancel: &'c AtomicBool,
) -> impl Iterator<Item = Passage<'a>> + 'c {
    passages
        .take_while(move |_| !cancel.load(Ordering::Relaxed))
        .flat_map(|p| {
            p.text
                .split_sentence_bound_indices()
                .filter_map(move |(i, s)| {
                    let text = s.trim_start();
                    let offset = p.offset + i + s.len() - text.len();
                    (!text.is_empty()).then(|| Passage {
                        text: text.trim_end(),
                        offset,
                    })
                })
        })
        .fuse()
}

// Grow both windows one position at a time. A nearby insertion takes only
// a few probes even in a large file full of repeated lines.
fn gap<'a>(
    left: &mut Side<'a, impl Iterator<Item = Passage<'a>>>,
    right: &mut Side<'a, impl Iterator<Item = Passage<'a>>>,
    cancel: &AtomicBool,
) -> Result<(usize, usize), String> {
    let (mut a, mut b) = (HashMap::new(), HashMap::new());
    for i in 0..LOOKAHEAD {
        if cancel.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        let (x, y) = (left.at(i), right.at(i));
        if x.is_none() && y.is_none() {
            break;
        }
        if let Some(x) = x {
            if let Some(&j) = b.get(&x) {
                return Ok((i, j));
            }
            a.entry(x).or_insert(i);
        }
        if let Some(y) = y {
            if let Some(&j) = a.get(&y) {
                return Ok((j, i));
            }
            b.entry(y).or_insert(i);
        }
    }
    // No anchor in this window. Align the gap by position. At least one
    // side is exhausted or the output is already longer than MAX_CHANGES.
    Ok((left.pending.len(), right.pending.len()))
}

fn excerpt(p: Passage<'_>, focus: usize) -> Span {
    let mut start = 0;
    let mut end = p.text.len();
    if p.text.len() > EXCERPT && p.text.chars().nth(EXCERPT).is_some() {
        start = p.text[..focus]
            .char_indices()
            .rev()
            .nth(EXCERPT / 4 - 1)
            .map_or(0, |(j, _)| j);
        if let Some((j, _)) = p.text[start..].char_indices().nth(EXCERPT) {
            end = start + j;
        }
    }
    Span {
        start: p.offset + start,
        end: p.offset + end,
    }
}

// Keep offsets on original UTF-8 boundaries even when the whitespace at
// the start of a long paragraph differs in the two documents.
fn first_difference(a: &str, b: &str) -> (usize, usize) {
    fn chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
        let mut space = false;
        text.char_indices().filter_map(move |(i, c)| {
            let previous = space;
            space = c.is_whitespace();
            (!space || !previous).then_some((i, if space { ' ' } else { c }))
        })
    }
    let (mut left, mut right) = (chars(a), chars(b));
    loop {
        match (left.next(), right.next()) {
            (Some((_, x)), Some((_, y))) if x == y => continue,
            (x, y) => return (x.map_or(a.len(), |(i, _)| i), y.map_or(b.len(), |(i, _)| i)),
        }
    }
}

impl Diff {
    fn record(&mut self, a: Option<Passage<'_>>, b: Option<Passage<'_>>) {
        match (&a, &b) {
            (Some(_), Some(_)) => self.changed += 1,
            (Some(_), None) => self.removed += 1,
            (None, Some(_)) => self.added += 1,
            (None, None) => return,
        }
        if self.changes.len() == MAX_CHANGES {
            self.truncated = true;
            return;
        }
        let (i, j) = match (&a, &b) {
            (Some(x), Some(y)) => first_difference(x.text, y.text),
            _ => (0, 0),
        };
        self.changes
            .push((a.map(|p| excerpt(p, i)), b.map(|p| excerpt(p, j))));
    }
}

pub(super) fn compare<'a>(
    left: impl Iterator<Item = Passage<'a>>,
    right: impl Iterator<Item = Passage<'a>>,
    cancel: &AtomicBool,
) -> Result<Diff, String> {
    let mut left = Side {
        source: sentences(left, cancel),
        pending: VecDeque::new(),
    };
    let mut right = Side {
        source: sentences(right, cancel),
        pending: VecDeque::new(),
    };
    let mut diff = Diff::default();
    loop {
        let (x, y) = (left.at(0), right.at(0));
        if cancel.load(Ordering::Relaxed) {
            return Err("Comparison cancelled.".into());
        }
        match (x, y) {
            (None, None) => return Ok(diff),
            (Some(a), Some(b)) if a == b => {
                left.pending.pop_front();
                right.pending.pop_front();
            }
            (Some(_), None) => diff.record(left.pending.pop_front(), None),
            (None, Some(_)) => diff.record(None, right.pending.pop_front()),
            _ => {
                if left.reflowed(&mut right) {
                    continue;
                }
                let (mut n, mut m) = gap(&mut left, &mut right, cancel)?;
                while n > 0 || m > 0 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Comparison cancelled.".into());
                    }
                    if n > m && (m == 0 || left.skip_before(right.pending[0].text, n - m) > 0) {
                        diff.record(left.pending.pop_front(), None);
                        n -= 1;
                    } else if m > n
                        && (n == 0 || right.skip_before(left.pending[0].text, m - n) > 0)
                    {
                        diff.record(None, right.pending.pop_front());
                        m -= 1;
                    } else {
                        diff.record(left.pending.pop_front(), right.pending.pop_front());
                        n -= 1;
                        m -= 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> impl Iterator<Item = Passage<'_>> {
        let mut offset = 0;
        text.split_inclusive('\n').map(move |line| {
            let p = Passage { offset, text: line };
            offset += line.len();
            p
        })
    }

    fn diff(a: &str, b: &str) -> Diff {
        compare(lines(a), lines(b), &AtomicBool::new(false)).unwrap()
    }

    fn excerpt<'a>(text: &'a str, span: &Option<Span>) -> &'a str {
        let span = span.as_ref().unwrap();
        &text[span.start..span.end]
    }

    #[test]
    fn aligns_insertions_edits_and_deletions_in_reading_order() {
        let a = "Intro\nPrice €15\nNotes\nObsolete\nEnd";
        let b = "Intro\nExtra\nPrice €16\nNotes\nEnd";
        let d = diff(a, b);
        assert_eq!((d.added, d.changed, d.removed), (1, 1, 1));
        assert!(!d.truncated);
        assert!(d.changes[0].0.is_none());
        assert_eq!(excerpt(b, &d.changes[0].1), "Extra");
        assert_eq!(excerpt(a, &d.changes[1].0), "Price €15");
        assert_eq!(excerpt(b, &d.changes[1].1), "Price €16");
        assert_eq!(excerpt(a, &d.changes[2].0), "Obsolete");
        assert!(d.changes[2].1.is_none());
    }

    #[test]
    fn ignores_blank_lines_and_unicode_spacing_but_keeps_case_and_punctuation() {
        let a = "   İstanbul   İzmir \n\nCafé\nPaid?\n\n";
        let b = "İstanbul\u{a0}İzmir\ncafé\nPaid!";
        let d = diff(a, b);
        assert_eq!((d.added, d.changed, d.removed), (0, 2, 0));
        assert_eq!(excerpt(a, &d.changes[0].0), "Café");
        assert_eq!(excerpt(b, &d.changes[1].1), "Paid!");
    }

    #[test]
    fn ignores_rewrapped_text_without_hiding_subsequent_edits() {
        let a = "A short\nnotice about\ntaxes.\nTax 15%";
        let b = "A short notice\nabout taxes.\nTax 20%";
        let d = diff(a, b);
        assert_eq!(d.changes.len(), 1);
        assert_eq!(excerpt(a, &d.changes[0].0), "Tax 15%");
        assert_eq!(excerpt(b, &d.changes[0].1), "Tax 20%");
        assert!(!diff("a\nb\nc", "a b x").changes.is_empty());
    }

    #[test]
    fn returns_original_offsets_for_an_edit_inside_a_paragraph() {
        let a = "Özet\n  Début.   Tarih 2026-02-01. Fin.";
        let b = "Özet\nDébut. Tarih 2026-12-01. Fin.";
        let d = diff(a, b);
        assert_eq!(d.changes.len(), 1);
        assert_eq!(excerpt(a, &d.changes[0].0), "Tarih 2026-02-01.");
        assert_eq!(excerpt(b, &d.changes[0].1), "Tarih 2026-12-01.");
    }

    #[test]
    fn long_multibyte_excerpts_include_the_edit() {
        let a = format!("{}20€{}", "ça  ".repeat(250), "月".repeat(500));
        let b = format!("{}25€{}", "ça\t".repeat(250), "月".repeat(500));
        let d = diff(&a, &b);
        assert_eq!(d.changed, 1);
        let before = excerpt(&a, &d.changes[0].0);
        let after = excerpt(&b, &d.changes[0].1);
        assert!(before.contains("20€") && before.chars().count() <= EXCERPT);
        assert!(after.contains("25€") && after.chars().count() <= EXCERPT);
    }

    #[test]
    fn counts_beyond_the_display_limit_even_without_a_common_line() {
        let n = LOOKAHEAD * 3;
        let d = diff(&"old\n".repeat(n), &"new\n".repeat(n));
        assert_eq!(d.changed, n);
        assert_eq!(d.changes.len(), MAX_CHANGES);
        assert!(d.truncated);
        assert!(!diff("", &"new\n".repeat(MAX_CHANGES)).truncated);
    }

    #[test]
    fn handles_repeated_lines_and_empty_inputs() {
        let lines = "Heading\n".repeat(LOOKAHEAD + 1);
        let d = diff(&lines, &format!("Inserted\n{lines}"));
        assert_eq!((d.added, d.changed, d.removed), (1, 0, 0));
        assert!(diff("", "\t  \n").changes.is_empty());
    }

    #[test]
    fn honors_cancellation_while_reading() {
        let cancel = AtomicBool::new(false);
        let right = lines("1\n2\n3").inspect(|p| {
            if p.offset == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(compare(lines("4\n5\n6"), right, &cancel).is_err());
    }
}

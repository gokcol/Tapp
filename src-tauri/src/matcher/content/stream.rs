//! Direct literal searches on large text files. Keep enough original text
//! around the next possible hit for a full preview, even across read boundaries.
use super::{
    ContentRule, Fold, Locations, Matches, PreviewWindow, Section, MAX_TEXT, PREVIEW_AFTER,
    PREVIEW_BEFORE,
};
use crate::document::{check, plain_text, validate_text};
use std::{
    io::{Read, Seek},
    sync::atomic::AtomicBool,
};
use unicode_normalization::{is_nfc_quick, IsNormalized};

const BLOCK: usize = 64 * 1024;

pub(super) fn eligible(ext: &str, len: u64, rules: &[&ContentRule], cache: bool) -> bool {
    len >= (BLOCK * 4) as u64
        // UTF-8 can shrink by a three-byte BOM. UTF-16 always falls back.
        && (!cache || len > super::local::MAX_CACHED_TEXT as u64 + 3)
        && matches!(rules, [rule] if rule.literal_width.is_some())
        && plain_text(ext)
}

#[derive(Debug)]
pub(super) enum Outcome {
    Miss,
    Hit(Option<Box<Matches>>),
    Fallback,
}

// Preserve byte offsets and avoid splitting a context-sensitive transformation.
// The regular matcher handles the less common length-changing cases.
fn stable_offsets(text: &str, fold: &Fold) -> bool {
    if !fold.case_sensitive && fold.turkish && text.contains(['I', 'İ']) {
        return false;
    }
    if text.is_ascii() {
        return true;
    }
    fold.diacritics_sensitive
        && is_nfc_quick(text.chars()) == IsNormalized::Yes
        && (fold.case_sensitive
            || text.chars().filter(|c| !c.is_ascii()).all(|c| {
                let mut lower = c.to_lowercase();
                c != 'Σ'
                    && lower.next().is_some_and(|v| v.len_utf8() == c.len_utf8())
                    && lower.next().is_none()
            }))
}

pub(super) fn search(
    mut file: impl Read + Seek,
    rule: &ContentRule,
    fold: &Fold,
    requested: Option<usize>,
    cancel: &AtomicBool,
) -> Result<Outcome, &'static str> {
    let outcome = scan(&mut file, rule, fold, requested, cancel)?;
    if matches!(outcome, Outcome::Fallback) {
        check(cancel)?;
        file.rewind().map_err(|_| "unreadable")?;
    }
    Ok(outcome)
}

fn scan(
    mut file: impl Read,
    rule: &ContentRule,
    fold: &Fold,
    requested: Option<usize>,
    cancel: &AtomicBool,
) -> Result<Outcome, &'static str> {
    let Some(width) = rule.literal_width else {
        return Ok(Outcome::Fallback);
    };
    let mut buf = vec![0; BLOCK];
    let (mut used, mut consumed, mut resume, mut lines) = (0, 0, 0, 0);
    let mut window = PreviewWindow::new(requested);
    let mut result = Matches::default();
    let mut non_blank = false;
    let locations = Locations::default();
    loop {
        while used < BLOCK {
            check(cancel)?;
            let n = file.read(&mut buf[used..]).map_err(|_| "unreadable")?;
            if n == 0 {
                break;
            }
            used += n;
        }
        let eof = used < BLOCK;
        if consumed == 0 {
            if buf[..used].starts_with(&[0xff, 0xfe]) || buf[..used].starts_with(&[0xfe, 0xff]) {
                return Ok(Outcome::Fallback);
            }
            if buf[..used].starts_with(b"\xef\xbb\xbf") {
                buf.copy_within(3..used, 0);
                used -= 3;
            }
        }
        if consumed + used > MAX_TEXT {
            return Err("too large");
        }
        let text = match std::str::from_utf8(&buf[..used]) {
            Ok(s) => s,
            Err(e) if !eof && e.error_len().is_none() => {
                // A UTF-8 sequence cut by the block edge stays in the suffix.
                std::str::from_utf8(&buf[..e.valid_up_to()]).map_err(|_| "unreadable")?
            }
            Err(_) => return Err("unreadable"),
        };
        validate_text(text, cancel)?;
        if !stable_offsets(text, fold) {
            return Ok(Outcome::Fallback);
        }
        non_blank |= !text.trim().is_empty();

        // Phrase whitespace matches an arbitrary run. Leave at least width+1
        // non-space characters, then a full trailing excerpt and its ellipsis.
        // If that would require an unbounded suffix, use the ordinary reader.
        let cutoff = if eof {
            text.len()
        } else if let Some((at, _)) = text
            .char_indices()
            .rev()
            .skip(PREVIEW_AFTER + 1)
            .filter(|(_, c)| !c.is_whitespace())
            .nth(width)
        {
            at
        } else {
            return Ok(Outcome::Fallback);
        };
        let mut next = cutoff;
        let section = Section {
            text,
            locations: &locations,
        };
        if !rule.negative || result.match_count == 0 {
            fold.with_text(text, false, |haystack| {
                for hit in rule.patterns[0].find_iter(&haystack[resume..]) {
                    let start = resume + hit.start();
                    if start >= cutoff {
                        break;
                    }
                    check(cancel)?;
                    let end = resume + hit.end();
                    next = next.max(end);
                    result.match_count += 1;
                    if rule.negative {
                        // Still validate the remainder of the file before returning.
                        break;
                    }
                    if window.take() {
                        result.push(section.excerpt_with_lines(start..end, lines));
                    }
                }
                Ok::<_, &'static str>(())
            })?;
        }
        if eof {
            break;
        }

        // Search resumes after a complete non-overlapping hit. Retain 60
        // preceding characters and one more to distinguish a leading ellipsis.
        let Some((drop, _)) = text[..next].char_indices().rev().nth(PREVIEW_BEFORE) else {
            return Ok(Outcome::Fallback);
        };
        if drop < BLOCK / 2 {
            return Ok(Outcome::Fallback);
        }
        if window.remaining > 0 {
            lines += text[..drop].bytes().filter(|b| *b == b'\n').count();
        }
        buf.copy_within(drop..used, 0);
        used -= drop;
        consumed += drop;
        resume = next - drop;
    }
    check(cancel)?;
    if !non_blank {
        return Err("no text");
    }
    Ok(match (rule.negative, result.match_count != 0) {
        (true, false) => Outcome::Hit(None),
        (false, true) => Outcome::Hit(Some(Box::new(result))),
        _ => Outcome::Miss,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        matcher::{
            content::{Document, DocumentScan, ReadTask},
            Matcher,
        },
        search::Query,
    };
    use std::io::Cursor;

    static ACTIVE: AtomicBool = AtomicBool::new(false);

    fn query(op: &str, value: &str) -> Query {
        serde_json::from_value(serde_json::json!({
            "roots": [], "mode": "thorough", "any": false, "hidden": false,
            "packages": false, "case_sensitive": false, "max_depth": 5,
            "rules": [{"field": "content", "op": op, "value": value}]
        }))
        .unwrap()
    }

    fn compare(data: &[u8], q: &Query, page: Option<usize>) {
        let matcher = Matcher::compile(q).unwrap();
        let rule = &matcher.content_rules[0];
        let expected = Document::decode(data, "txt", "", &ACTIVE)
            .unwrap()
            .evaluate(&[rule], &matcher, &ACTIVE, &[], page);
        let actual = search(Cursor::new(data), rule, &matcher.fold, page, &ACTIVE).unwrap();
        match (actual, expected) {
            (Outcome::Miss, None) => (),
            (Outcome::Hit(a), Some(b)) => {
                assert_eq!(
                    serde_json::to_value(a).unwrap(),
                    serde_json::to_value(b).unwrap()
                );
            }
            pair => panic!("differing results: {pair:?}"),
        }
    }

    #[test]
    fn phrases_preserve_excerpts_counts_and_lines_at_block_edges() {
        let mut data = "\u{feff}".to_owned();
        for n in [
            BLOCK - 4,
            2 * BLOCK - 219,
            3 * BLOCK - 505,
            4 * BLOCK,
            5 * BLOCK + 1,
        ] {
            data.push_str(&"a\n".repeat((n - data.len()) / 2));
            data.push_str("AnNuaL\n\t budget 😊 résumé annual budget.\n");
        }
        data.push_str("annual budget");
        for page in [None, Some(0), Some(5), Some(10), Some(100)] {
            compare(data.as_bytes(), &query("contains", "annual budget"), page);
        }
        for phrase in ["missing", "annual budget"] {
            compare(data.as_bytes(), &query("not_contains", phrase), None);
        }
        // A hit spanning a split must not be rediscovered in the overlap.
        compare(
            &vec![b'a'; BLOCK * 2],
            &query("contains", "aaa"),
            Some(21817),
        );
    }

    #[test]
    fn utf8_split_inside_character_keeps_location_and_case() {
        let text = format!(
            "{}résumé\tRÉSUMÉ{}",
            "x".repeat(BLOCK - 2),
            "y".repeat(BLOCK)
        );
        compare(text.as_bytes(), &query("contains", "résumé"), Some(0));
    }

    #[test]
    fn cancellation_and_invalid_trailers_never_produce_matches() {
        for op in ["contains", "not_contains"] {
            let matcher =
                Matcher::compile(&query(op, if op == "contains" { "aaa" } else { "xyz" })).unwrap();
            let rule = &matcher.content_rules[0];
            let mut data = vec![b'a'; 2 * BLOCK];
            for tail in [0, 127, 0xff, 0xe2] {
                data.push(tail);
                assert_eq!(
                    search(Cursor::new(&data), rule, &matcher.fold, None, &ACTIVE).unwrap_err(),
                    "unreadable"
                );
                data.pop();
            }
            assert_eq!(
                search(
                    Cursor::new(&data),
                    rule,
                    &matcher.fold,
                    None,
                    &AtomicBool::new(true)
                )
                .unwrap_err(),
                "cancelled"
            );
            assert_eq!(
                search(Cursor::new(b" \n "), rule, &matcher.fold, None, &ACTIVE).unwrap_err(),
                "no text"
            );
        }
    }

    #[test]
    fn streaming_reader_enforces_text_limit_and_falls_back_for_unbounded_spaces() {
        let matcher = Matcher::compile(&query("contains", "annual budget")).unwrap();
        let rule = &matcher.content_rules[0];
        let large = std::io::repeat(b'x').take((MAX_TEXT + 1) as u64);
        assert_eq!(
            scan(large, rule, &matcher.fold, None, &ACTIVE).unwrap_err(),
            "too large"
        );
        let data = format!("annual{}budget", " ".repeat(BLOCK * 4));
        let mut file = Cursor::new(data.as_bytes());
        assert!(matches!(
            search(&mut file, rule, &matcher.fold, None, &ACTIVE),
            Ok(Outcome::Fallback)
        ));
        assert_eq!(file.position(), 0);
    }

    #[test]
    fn whole_text_fallback_restarts_on_the_same_handle() {
        let mut q = query("contains", "izmir");
        q.language = "tr".into();
        let matcher = Matcher::compile(&q).unwrap();
        let rule = &matcher.content_rules[0];
        let text = format!("{}\nİZMİR", "a".repeat(4 * BLOCK));
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.md");
        for data in [text.as_bytes(), &utf16] {
            let mut cursor = Cursor::new(data);
            assert!(matches!(
                search(&mut cursor, rule, &matcher.fold, None, &ACTIVE),
                Ok(Outcome::Fallback)
            ));
            assert_eq!(cursor.position(), 0);
            std::fs::write(&path, data).unwrap();
            let task = ReadTask {
                path: path.clone(),
                meta: path.metadata().unwrap(),
                ext: "md".into(),
                rules: vec![rule],
            };
            assert!(eligible(&task.ext, task.meta.len(), &task.rules, false));
            assert!(!eligible(&task.ext, task.meta.len(), &task.rules, true));
            let row = task.read(&matcher, None, &ACTIVE, None).unwrap().0.unwrap();
            let result = row.matches.unwrap();
            assert_eq!(result.match_count, 1);
            assert_eq!(result.previews[0].hit, "İZMİR");
            assert_eq!(result.previews[0].location, "Line 2");
        }
    }

    #[test]
    fn high_pressure_releases_parallel_readers_and_recovery_restarts_them() {
        let q = query("contains", "hello");
        let matcher = Matcher::compile(&q).unwrap();
        let mut scan = DocumentScan::new(&matcher, &ACTIVE, false, &q);
        assert!(scan.pool.is_none());
        scan.workers = 2;
        scan.adapt_readers(false);
        assert_eq!(scan.pool.as_ref().unwrap().current_num_threads(), 2);
        scan.adapt_readers(true);
        assert!(scan.pool.is_none());
        scan.adapt_readers(false);
        assert!(scan.pool.is_some());
    }
}

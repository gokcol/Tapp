//! Document expressions. Parse before case folding so that quoted operator
//! names and literal "and" remain searchable. Compile each term only once.
use super::Fold;
use regex::Regex;
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug)]
pub(super) struct Expression(Node);

#[derive(Debug)]
enum Node<T = Regex> {
    Word(T),
    Near(T, T, usize),
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

enum Token {
    Text(String),
    Near(usize),
    And,
    Or,
    Not,
    Open,
    Close,
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    if input.len() > 8192 {
        return Err("Shorten the expression to 8 KiB or less.".into());
    }
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    let mut terms = 0;
    while let Some(ch) = chars.next() {
        let token = match ch {
            c if c.is_whitespace() => continue,
            '(' => Token::Open,
            ')' => Token::Close,
            '"' => {
                let mut text = String::new();
                loop {
                    match chars.next() {
                        None => {
                            return Err("Close the double quote at the end of the phrase.".into())
                        }
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            text.push(chars.next().unwrap());
                        }
                        Some(c) => text.push(c),
                    }
                }
                Token::Text(text)
            }
            _ => {
                let mut word = String::from(ch);
                while let Some(c) =
                    chars.next_if(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '"'))
                {
                    word.push(c);
                }
                match word.as_str() {
                    "AND" => Token::And,
                    "OR" => Token::Or,
                    "NOT" => Token::Not,
                    s if s == "NEAR" || s.starts_with("NEAR/") => {
                        let n = s
                            .strip_prefix("NEAR/")
                            .filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
                            .and_then(|digits| digits.parse().ok())
                            .filter(|n| *n <= 1000)
                            .ok_or(
                                "Use NEAR/0 through NEAR/1000 between two words or quoted phrases.",
                            )?;
                        Token::Near(n)
                    }
                    _ => Token::Text(word),
                }
            }
        };
        if matches!(token, Token::Text(_)) {
            terms += 1;
            if terms > 64 {
                return Err("Use at most 64 terms in one expression.".into());
            }
        }
        tokens.push(token);
    }
    Ok(tokens)
}

struct Parser<'a, T> {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    literal: &'a dyn Fn(&str) -> Result<T, String>,
}

impl<T> Parser<'_, T> {
    fn or(&mut self, depth: usize) -> Result<Node<T>, String> {
        let mut expr = self.and(depth)?;
        while self.tokens.next_if(|t| matches!(t, Token::Or)).is_some() {
            expr = Node::Or(Box::new(expr), Box::new(self.and(depth)?));
        }
        Ok(expr)
    }

    fn and(&mut self, depth: usize) -> Result<Node<T>, String> {
        let mut expr = self.factor(depth)?;
        while self.tokens.next_if(|t| matches!(t, Token::And)).is_some() {
            expr = Node::And(Box::new(expr), Box::new(self.factor(depth)?));
        }
        Ok(expr)
    }

    fn factor(&mut self, depth: usize) -> Result<Node<T>, String> {
        if depth > 16 {
            return Err("Use at most 16 levels of parentheses and NOT.".into());
        }
        match self.tokens.next() {
            Some(Token::Not) => Ok(Node::Not(Box::new(self.factor(depth + 1)?))),
            Some(Token::Open) => {
                let group = self.or(depth + 1)?;
                if !matches!(self.tokens.next(), Some(Token::Close)) {
                    return Err("Close the parenthesized expression with ).".into());
                }
                Ok(group)
            }
            Some(Token::Text(first)) => {
                let first = (self.literal)(&first)?;
                if let Some(Token::Near(n)) = self.tokens.next_if(|t| matches!(t, Token::Near(_))) {
                    let Some(Token::Text(second)) = self.tokens.next() else {
                        return Err("Enter a word or quoted phrase after NEAR/n.".into());
                    };
                    Ok(Node::Near(first, (self.literal)(&second)?, n))
                } else {
                    Ok(Node::Word(first))
                }
            }
            _ => Err("Expected a word, quoted phrase, NOT or a parenthesized expression.".into()),
        }
    }

    fn parse(value: &str, literal: impl Fn(&str) -> Result<T, String>) -> Result<Node<T>, String> {
        let mut parser = Parser {
            tokens: tokenize(value)?.into_iter().peekable(),
            literal: &literal,
        };
        let root = parser.or(0)?;
        match parser.tokens.next() {
            None => Ok(root),
            Some(Token::Close) => Err("Remove the extra closing parenthesis.".into()),
            Some(Token::Near(_)) => Err(
                "NEAR/n takes two words or quoted phrases. Combine pairs with AND or OR.".into(),
            ),
            _ => Err("Use AND or OR between terms, or put a phrase in double quotes.".into()),
        }
    }
}

// The index can only disprove positive terms. An unknown OR branch means
// that the entire OR has no safe filter. Either side of AND or NEAR is
// independently necessary. Never send raw expression syntax to SQLite.
pub(super) fn prefilter(value: &str, grams: fn(&str) -> Option<String>) -> Option<String> {
    fn both(a: Option<String>, b: Option<String>) -> Option<String> {
        match (a, b) {
            (Some(a), Some(b)) => Some(format!("({a}) AND ({b})")),
            (a, b) => a.or(b),
        }
    }
    fn plan(node: Node<Option<String>>) -> Option<String> {
        match node {
            Node::Word(a) => a,
            Node::Not(_) => None,
            Node::Near(a, b, _) => both(a, b),
            Node::And(a, b) => both(plan(*a), plan(*b)),
            Node::Or(a, b) => Some(format!("({}) OR ({})", plan(*a)?, plan(*b)?)),
        }
    }
    let root = Parser::parse(value, |s| Ok(grams(s))).ok()?;
    plan(root).filter(|s| s.len() <= 512)
}

type Hits<'a> = Box<dyn Iterator<Item = Range<usize>> + 'a>;

impl Expression {
    pub(super) fn compile(value: &str, fold: &Fold) -> Result<Self, String> {
        Parser::parse(value, |value| {
            fold.with_text(value, false, |s| {
                let body = s
                    .split_whitespace()
                    .map(regex::escape)
                    .collect::<Vec<_>>()
                    .join(r"\s+");
                if body.is_empty() {
                    return Err("A quoted phrase must contain searchable text.".into());
                }
                Regex::new(&format!(r"\b{{start-half}}{body}\b{{end-half}}"))
                    .map_err(|_| "Shorten the quoted phrase.".into())
            })
        })
        .map(Self)
    }

    // The first match proves a leaf. Retain its iterator (never a document-wide
    // array of hits) only if that branch contributes to the final answer.
    #[cfg(test)]
    pub(super) fn evaluate(
        &self,
        haystack: &str,
        cancel: &AtomicBool,
        incomplete: bool,
        ranges: &mut Vec<Range<usize>>,
        limit: usize,
        skip: &mut usize,
    ) -> Option<usize> {
        self.visit(haystack, cancel, incomplete, |hit| {
            if *skip > 0 {
                *skip -= 1;
            } else if ranges.len() < limit {
                ranges.push(hit);
            }
        })
    }

    pub(super) fn visit(
        &self,
        haystack: &str,
        cancel: &AtomicBool,
        incomplete: bool,
        mut record: impl FnMut(Range<usize>),
    ) -> Option<usize> {
        let mut streams = Vec::new();
        if !self
            .0
            .collect(haystack, cancel, incomplete, false, &mut streams)
            || cancel.load(Ordering::Relaxed)
        {
            return None;
        }
        // Merge in document order, deduplicating hits from repeated clauses.
        // Pagination never retains more than one pending hit per stream.
        let mut heap = BinaryHeap::new();
        for (i, stream) in streams.iter_mut().enumerate() {
            if let Some(hit) = stream.next() {
                heap.push(Reverse((hit.start, hit.end, i)));
            }
        }
        let mut previous = None;
        let mut count = 0;
        while let Some(Reverse((start, end, i))) = heap.pop() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if previous != Some((start, end)) {
                count += 1;
                previous = Some((start, end));
                record(start..end);
            }
            if let Some(hit) = streams[i].next() {
                heap.push(Reverse((hit.start, hit.end, i)));
            }
        }
        Some(count)
    }
}

impl Node {
    // Push NOT down to the leaves using De Morgan's laws. A missing term
    // cannot prove a negative when part of a document was unreadable.
    fn collect<'a>(
        &'a self,
        text: &'a str,
        cancel: &'a AtomicBool,
        incomplete: bool,
        negated: bool,
        out: &mut Vec<Hits<'a>>,
    ) -> bool {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        match self {
            Self::Not(node) => node.collect(text, cancel, incomplete, !negated, out),
            Self::And(a, b) | Self::Or(a, b) => {
                let mark = out.len();
                let either = matches!(self, Self::Or(..)) != negated;
                let first = a.collect(text, cancel, incomplete, negated, out);
                if !first && !either {
                    return false;
                }
                let second = b.collect(text, cancel, incomplete, negated, out);
                if !second && !either {
                    out.truncate(mark);
                    return false;
                }
                first || second
            }
            Self::Word(word) => {
                if negated {
                    return !incomplete && !word.is_match(text);
                }
                let mut hits = word.find_iter(text).map(|m| m.range()).peekable();
                if hits.peek().is_none() {
                    return false;
                }
                out.push(Box::new(hits));
                true
            }
            Self::Near(a, b, n) => {
                let mut hits = nearby(text, a, b, *n, cancel).peekable();
                if negated {
                    return !incomplete && hits.peek().is_none();
                }
                if hits.peek().is_none() {
                    return false;
                }
                out.push(Box::new(hits));
                out.push(Box::new(nearby(text, b, a, *n, cancel)));
                true
            }
        }
    }
}

// Return each A that has a distinct, non-overlapping B on either side.
// Only the nearest B in each direction matters. All cursors move forward.
// For runs of many As separated from B by long gaps, consume the word
// budget once per gap rather than rescanning up to n words per occurrence.
fn nearby<'a>(
    text: &'a str,
    a: &'a Regex,
    b: &'a Regex,
    n: usize,
    cancel: &'a AtomicBool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut before = b.find_iter(text).peekable();
    let mut after = b.find_iter(text).peekable();
    let mut left = None;
    let mut min_end = None;
    a.find_iter(text)
        .map_while(move |hit| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            while let Some(prev) = before.next_if(|other| other.end() <= hit.start()) {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                left = Some((prev.end(), n));
            }
            if let Some((start, remaining)) = left.take() {
                let gap = text[start..hit.start()]
                    .unicode_words()
                    .take(remaining + 1)
                    .count();
                if gap <= remaining {
                    left = Some((hit.start(), remaining - gap));
                    return Some(Some(hit.range()));
                }
            }
            while after.next_if(|other| other.start() < hit.end()).is_some() {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                min_end = None;
            }
            let Some(next) = after.peek() else {
                // An overlapping B can still be the left neighbor of a later A.
                return before.peek().map(|_| None);
            };
            let minimum = min_end.get_or_insert_with(|| {
                let gap = &text[hit.end()..next.start()];
                gap.unicode_word_indices()
                    .rev()
                    .nth(n)
                    .map_or(hit.end(), |(at, word)| hit.end() + at + word.len())
            });
            Some((hit.end() >= *minimum).then(|| hit.range()))
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: Fold = Fold {
        case_sensitive: false,
        diacritics_sensitive: true,
        turkish: false,
    };

    fn query<'a>(s: &str, text: &'a str, incomplete: bool) -> Option<Vec<&'a str>> {
        let mut ranges = Vec::new();
        let count = Expression::compile(s, &DEFAULT).unwrap().evaluate(
            text,
            &AtomicBool::new(false),
            incomplete,
            &mut ranges,
            32,
            &mut 0,
        )?;
        assert_eq!(count, ranges.len());
        Some(ranges.into_iter().map(|r| &text[r]).collect())
    }

    #[test]
    fn precedence_and_grouping_only_highlight_successful_branches() {
        assert_eq!(query("a OR b AND c", "a b", false), Some(vec!["a"]));
        assert_eq!(query("(a OR b) AND c", "a b", false), None);
        assert_eq!(
            query("(a OR b) AND NOT c", "a b", false),
            Some(vec!["a", "b"])
        );
        assert_eq!(query("NOT (a AND b) OR c", "a c", false), Some(vec!["c"]));
        assert_eq!(query("NOT (a OR b)", "c", false), Some(vec![]));
        assert_eq!(
            query("red OR (blue AND red) OR blue", "blue red", false),
            Some(vec!["blue", "red"])
        );
        assert_eq!(query("NOT a NEAR/0 b", "a x b", false), Some(vec![]));
    }

    #[test]
    fn incomplete_text_can_prove_presence_but_not_absence() {
        for q in [
            "NOT beta",
            "NOT (alpha AND beta)",
            "NOT alpha NEAR/3 beta",
            "alpha AND NOT beta",
        ] {
            assert_eq!(query(q, "alpha", true), None, "{q}");
        }
        for q in [
            "NOT NOT alpha",
            "alpha OR NOT beta",
            "NOT (NOT alpha AND beta)",
        ] {
            assert_eq!(query(q, "alpha", true), Some(vec!["alpha"]), "{q}");
        }
    }

    #[test]
    fn literals_are_folded_escaped_and_whole_words() {
        let s = r#""AND" AND "a+b project" AND "say \"hello\"""#;
        assert_eq!(
            query(s, "and a+b\n  project say \"hello\"", false),
            Some(vec!["and", "a+b\n  project", "say \"hello\""])
        );
        assert_eq!(query("red", "hundred redone red_line", false), None);
        assert_eq!(
            query("café AND 旅行", "café 旅行", false),
            Some(vec!["café", "旅行"])
        );
        let fold = Fold {
            turkish: true,
            diacritics_sensitive: false,
            ..DEFAULT
        };
        let expr = Expression::compile("ISPARTA AND İZMİR AND Café", &fold).unwrap();
        let mut ranges = vec![];
        assert_eq!(
            expr.evaluate(
                "ısparta izmir cafe",
                &AtomicBool::new(false),
                false,
                &mut ranges,
                10,
                &mut 0
            ),
            Some(3)
        );
    }

    #[test]
    fn near_is_bidirectional_and_excludes_distant_or_overlapping_occurrences() {
        let s = r#""annual report" NEAR/1 tax"#;
        assert_eq!(
            query(s, "tax for annual report on tax but not tax", false),
            Some(vec!["tax", "annual report", "tax"])
        );
        assert_eq!(query(s, "annual report about the tax", false), None);
        assert_eq!(query("a NEAR/0 b", "a,\n• b", false), Some(vec!["a", "b"]));
        assert_eq!(query("a NEAR/0 a", "a", false), None);
        assert_eq!(
            query("a NEAR/0 a", "a a a", false),
            Some(vec!["a", "a", "a"])
        );
        assert_eq!(query(r#"a NEAR/1 "a x""#, "a x", false), None);
        assert_eq!(
            query(r#"a NEAR/1 "a x""#, "a x a", false),
            Some(vec!["a x", "a"])
        );
        assert_eq!(
            query("a NEAR/1 b", "a a a a b a a a", false),
            Some(vec!["a", "a", "b", "a", "a"])
        );
        assert_eq!(
            query("a NEAR/2 b", "a can’t — yürür b", false),
            Some(vec!["a", "b"])
        );
    }

    #[test]
    fn pagination_preserves_total_and_existing_ranges_in_bounded_space() {
        let stop = AtomicBool::new(false);
        let mut ranges = vec![0..1, 2..3];
        let text = "a b ".repeat(5000);
        let expr = Expression::compile("b OR a OR a", &DEFAULT).unwrap();
        let mut skip = 9996;
        assert_eq!(
            expr.evaluate(&text, &stop, false, &mut ranges, 5, &mut skip),
            Some(10000)
        );
        assert_eq!(
            ranges,
            [0..1, 2..3, 19992..19993, 19994..19995, 19996..19997]
        );
        assert_eq!(skip, 0);
        skip = 12;
        assert_eq!(
            expr.evaluate("a b a", &stop, false, &mut ranges, 5, &mut skip),
            Some(3)
        );
        assert_eq!(skip, 9);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            expr.evaluate(&text, &stop, false, &mut ranges, 5, &mut skip),
            None
        );
        assert_eq!(skip, 9);
    }

    #[test]
    fn syntax_and_limits_are_checked_before_search() {
        for s in [
            "",
            "  ",
            "()",
            "a)",
            "(a",
            "a AND",
            "a AND OR b",
            "NOT",
            "a b",
            "a and b",
            "a OR OR b",
            "\"\"",
            "\"unterminated",
            "a NEAR b",
            "a NEAR/1",
            "a NEAR/-1 b",
            "a NEAR/1001 b",
            "a NEAR/2 b NEAR/2 c",
            "a NEAR/1 (b OR c)",
        ] {
            assert!(Expression::compile(s, &DEFAULT).is_err(), "{s}");
        }
        assert!(Expression::compile(&"z".repeat(8193), &DEFAULT).is_err());
        assert!(Expression::compile(&format!("{}x", "NOT ".repeat(17)), &DEFAULT).is_err());
        assert!(Expression::compile(&format!("{}x", "x AND ".repeat(64)), &DEFAULT).is_err());
    }
}

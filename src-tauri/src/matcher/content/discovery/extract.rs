//! Extractive discovery: every result refers to untouched UTF-8 bytes in a
//! single source passage. No generated text, external services or document log.
use super::{Insights, Passage, Span};
use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        LazyLock,
    },
};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
use unicode_segmentation::UnicodeSegmentation;

const EXCERPT: usize = 600;
const WORD_LIMIT: usize = 1024;
const SUMMARY_POOL: usize = 32;

static STOP: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "a an the of and or is are be been it its was were at in to for that with this has have from as
    on by we will these those but they their there all you can could would should do does did about
    der die das dem den des ein eine einer eines einen und oder ist sind war wird werden wurde wurden
    im am aus fur uber mit von zu als zum zur hat haben nach durch bei
    le la les l d du de des un une en a au aux ce cette son par sur que est sont ete sera pour et ou il elle
    el los las del al y o por para con se su es fue sera ha han una los en como
    ve ya da bir bu ile icin olan olarak veya ilgili var mi
    what when where who which how much many whom whose why
    wer wann wo wie viel welcher welche welches was wem warum
    quand qui quoi quel quelle quels quelles combien comment pourquoi
    cuando donde quien quienes cual cuales cuanto cuantos que
    ne zaman kim nereye nerede nedir kac kadar hangi nasil neden"
        .split_ascii_whitespace()
        .collect()
});

static TIME_WORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "today tomorrow yesterday monday tuesday wednesday thursday friday saturday sunday
    heute morgen gestern montag dienstag mittwoch donnerstag freitag samstag sonntag
    demain hier lundi mardi mercredi jeudi vendredi samedi dimanche
    hoy manana ayer lunes martes miercoles jueves viernes sabado domingo
    yarin bugun dun pazartesi sali carsamba persembe cuma cumartesi pazar"
        .split_ascii_whitespace()
        .collect()
});

fn fold(raw: &str, buf: &mut String) {
    buf.clear();
    if raw.is_ascii() {
        buf.push_str(raw);
        buf.make_ascii_lowercase();
    } else {
        for ch in raw.nfd().filter(|c| !is_combining_mark(*c)) {
            match ch {
                'ı' => buf.push('i'),
                'ß' | 'ẞ' => buf.push_str("ss"),
                _ => buf.extend(ch.to_lowercase()),
            }
        }
    }
}

// Split French contractions and Turkish possessives without modifying offsets.
fn words(s: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = None;
    s.char_indices()
        .chain(std::iter::once((s.len(), '\0')))
        .filter_map(move |(i, c)| {
            if c.is_alphanumeric() || (start.is_some() && is_combining_mark(c)) {
                start.get_or_insert(i);
                None
            } else {
                start.take().map(|at| (at, &s[at..i]))
            }
        })
}

const MONTHS: [&str; 12] = [
    "jan january januar janvier enero ocak",
    "feb february februar fevrier fevr febrero subat",
    "mar march marz maerz mars marzo mart",
    "apr april avril abr abril nisan",
    "may mai mayo mayis",
    "jun june juni juin junio haziran",
    "jul july juli juillet juil julio temmuz",
    "aug august aout agosto agustos",
    "sep sept september septembre septiembre setiembre eylul",
    "oct october oktober okt octobre octubre ekim",
    "nov november novembre noviembre kasim",
    "dec december dezember dez decembre diciembre aralik",
];

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    // Restrict years to plausible document dates; validate day/month below.
    Regex::new(r"(?ix)(?:
        ((?:18|19|20|21)[0-9]{2})[-./]([0-9]{1,2})[-./]([0-9]{1,2}) |
        ([0-9]{1,2})[-./]([0-9]{1,2})[-./]((?:18|19|20|21)[0-9]{2}) |
        ([0-9]{1,2})(?:st|nd|rd|th|er|\.)?\s+(?:de\s+)?([\p{L}\p{M}]+)\.?\s+(?:de\s+)?((?:18|19|20|21)[0-9]{2}) |
        ([\p{L}\p{M}]+)\.?\s+([0-9]{1,2})(?:st|nd|rd|th)?,?\s+((?:18|19|20|21)[0-9]{2})
    )").unwrap()
});

// Checking the outside characters ourselves lets regex use its fast DFA
// even on non-ASCII text, where Unicode \b would require its slower engine.
fn standalone(text: &str, m: regex::Match<'_>) -> bool {
    !text[..m.start()].ends_with(char::is_alphanumeric)
        && !text[m.end()..].starts_with(char::is_alphanumeric)
}

fn month_number(s: &str) -> Option<u32> {
    if s.len() > 30 {
        return None;
    }
    let mut month = String::new();
    fold(s, &mut month);
    let i = MONTHS
        .iter()
        .position(|names| names.split_ascii_whitespace().any(|s| s == month))?;
    Some(i as u32 + 1)
}

fn dates(text: &str) -> impl Iterator<Item = (usize, &str)> {
    DATE.captures_iter(text).filter_map(|c| {
        let m = c.get(0)?;
        if !standalone(text, m) {
            return None;
        }
        if c.get(1).is_some() || c.get(4).is_some() {
            let mut separators = m.as_str().bytes().filter(|b| !b.is_ascii_digit());
            if separators.next() != separators.next() {
                return None;
            }
        }
        let number = |i: usize| c[i].parse::<u32>().unwrap_or_default();
        let (year, month, day) = if c.get(1).is_some() {
            (number(1), number(2), number(3))
        } else if c.get(4).is_some() {
            let (a, b) = (number(4), number(5));
            if b > 12 {
                (number(6), a, b)
            } else {
                (number(6), b, a)
            }
        } else {
            let (d, m, y) = if c.get(7).is_some() {
                (7, 8, 9)
            } else {
                (11, 10, 12)
            };
            (number(y), month_number(&c[m])?, number(d))
        };
        let days = match month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        (day > 0 && day <= days).then(|| (m.start(), m.as_str()))
    })
}

// Prefer explicit legal forms and institution names to guessing that any
// capitalized phrase identifies an organization.
static ORGANIZATION: LazyLock<Regex> = LazyLock::new(|| {
    let name = r"\p{Lu}[\p{L}\p{N}\p{M}’'&-]*";
    let join = r"(?:\s+(?:(?:de|du|des|la|of|and|und|ve|y|&)\s+)?)";
    let suffix = r"(?:Inc|LLC|LLP|Ltd(?:\.\s*Şti)?|Limited|Corporation|Corp|Company|PLC|GmbH|AG|KG|e\.V|SAS|SARL|S\.?A|S\.L|A\.Ş|AŞ|Group|Bankası|Bank|University|Universität|Université|Üniversitesi|Institute|Foundation|Vakfı|Derneği)";
    let prefix = r"(?:University|Universidad|Université|Universität|Ministry|Ministère|Ministerio|Institute|Banque|Banco|Fondation)";
    Regex::new(&format!(
        r"(?:{name}(?:{join}{name}){{0,5}},?\s+{suffix}|{prefix}(?:{join}{name}){{1,4}})"
    ))
    .unwrap()
});

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Analysis cancelled.".into())
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Sentence<'a> {
    text: &'a str,
    offset: usize,
}

impl Sentence<'_> {
    fn span(&self) -> Span {
        Span {
            start: self.offset,
            end: self.offset + self.text.len(),
        }
    }
}

fn sentences(p: Passage<'_>) -> impl Iterator<Item = Sentence<'_>> {
    // Unicode sentence boundaries may fall between a German day ordinal
    // and its month. Keep these together so the quote includes the date.
    let mut start = 0;
    p.text
        .split_sentence_bound_indices()
        .filter_map(move |(i, part)| {
            let end = i + part.len();
            if end < p.text.len()
                && part.trim_end().strip_suffix('.').is_some_and(|head| {
                    head.split_whitespace()
                        .next_back()
                        .is_some_and(|s| s.parse::<u8>().is_ok_and(|n| n <= 31))
                        && words(&p.text[end..])
                            .next()
                            .and_then(|(_, s)| month_number(s))
                            .is_some()
                })
            {
                return None;
            }
            let raw = &p.text[start..end];
            let offset = p.offset + start + raw.len() - raw.trim_start().len();
            start = end;
            let text = raw.trim();
            (!text.is_empty()).then_some(Sentence { text, offset })
        })
}

fn excerpt(s: Sentence<'_>, focus: usize) -> Sentence<'_> {
    if s.text.len() <= EXCERPT {
        return s;
    }
    let mut at = s.text.ceil_char_boundary(
        focus
            .saturating_sub(EXCERPT / 3)
            .min(s.text.len() - EXCERPT),
    );
    if at > 0 {
        if let Some(n) = s
            .text
            .get(at..focus)
            .and_then(|prefix| prefix.find(char::is_whitespace))
        {
            at += n;
        }
    }
    let end = s.text.floor_char_boundary((at + EXCERPT).min(s.text.len()));
    let slice = &s.text[at..end];
    let text = if end < s.text.len() {
        slice
            .rfind(char::is_whitespace)
            .filter(|i| *i > EXCERPT / 2)
            .map_or(slice, |i| &slice[..i])
    } else {
        slice
    };
    Sentence {
        text: text.trim(),
        offset: s.offset + at + text.len() - text.trim_start().len(),
    }
}

#[derive(Default)]
struct Terms(HashMap<String, (usize, Span)>);

impl Terms {
    fn observe(&mut self, key: &str, start: usize, len: usize, limit: usize) {
        if let Some((n, _)) = self.0.get_mut(key) {
            *n += 1;
            return;
        }
        // Misra-Gries counters keep recurring words even for huge vocabularies.
        if self.0.len() >= limit && limit == WORD_LIMIT {
            self.0.retain(|_, (n, _)| {
                *n -= 1;
                *n > 0
            });
        }
        if self.0.len() < limit {
            self.0.insert(
                key.to_owned(),
                (
                    1,
                    Span {
                        start,
                        end: start + len,
                    },
                ),
            );
        }
    }
    fn ranked(self) -> Vec<Span> {
        let mut terms: Vec<_> = self.0.into_values().collect();
        terms.sort_unstable_by_key(|(n, span)| (std::cmp::Reverse(*n), span.start));
        terms.into_iter().take(10).map(|(_, span)| span).collect()
    }
}

fn organizations(text: &str) -> impl Iterator<Item = (usize, &str)> {
    ORGANIZATION.find_iter(text).filter_map(|m| {
        if !standalone(text, m) {
            return None;
        }
        let mut name = m.as_str();
        if let Some((article, rest)) = name.split_once(' ') {
            if matches!(
                article,
                "The" | "Die" | "Das" | "Der" | "La" | "Le" | "El" | "A"
            ) {
                name = rest;
            }
        }
        (name.len() <= 180 && name.contains(char::is_whitespace))
            .then_some((m.end() - name.len(), name))
    })
}

pub(super) fn analyze<'a>(
    passages: impl Iterator<Item = Passage<'a>>,
    cancel: &AtomicBool,
) -> Result<Insights, String> {
    check(cancel)?;
    let mut keywords = Terms::default();
    let mut days = Terms::default();
    let mut orgs = Terms::default();
    let mut candidates: Vec<(usize, Sentence<'a>)> = Vec::with_capacity(SUMMARY_POOL);
    let mut key = String::new();
    for passage in passages {
        check(cancel)?;
        // Scan the whole passage for proper names and dates before sentence
        // splitting, which can interpret an abbreviation as a sentence end.
        let mut date_iter = passage
            .text
            .as_bytes()
            .iter()
            .any(u8::is_ascii_digit)
            .then(|| dates(passage.text))
            .into_iter()
            .flatten()
            .peekable();
        let mut org_iter = passage
            .text
            .contains(char::is_uppercase)
            .then(|| organizations(passage.text))
            .into_iter()
            .flatten()
            .peekable();
        let base = passage.offset;
        for s in sentences(passage) {
            let mut fact = false;
            let end = s.offset - base + s.text.len();
            while let Some((at, day)) = date_iter.next_if(|(at, _)| *at < end) {
                days.observe(day, base + at, day.len(), 128);
                fact = true;
            }
            while let Some((at, org)) = org_iter.next_if(|(at, _)| *at < end) {
                fold(org, &mut key);
                orgs.observe(&key, base + at, org.len(), 128);
                fact = true;
            }
            let mut count = 0;
            let mut useful = 0;
            for (i, word) in words(s.text) {
                count += 1;
                if word.len() > 64
                    || word.chars().nth(2).is_none()
                    || !word.starts_with(char::is_alphabetic)
                {
                    continue;
                }
                fold(word, &mut key);
                if STOP.contains(key.as_str()) {
                    continue;
                }
                keywords.observe(&key, s.offset + i, word.len(), WORD_LIMIT);
                useful += 1;
            }
            if useful == 0 || s.text.ends_with('?') {
                continue;
            }
            // Keep a small shortlist. Prefer a complete, informative sentence
            // with concrete details over headlines or very long tabular rows.
            let score = useful.min(8)
                + usize::from((5..=40).contains(&count)) * 4
                + usize::from(fact) * 4
                + usize::from(s.offset < 1024) * 2;
            let short = excerpt(s, 0);
            if candidates.iter().any(|(_, other)| other.text == short.text) {
                continue;
            }
            if candidates.len() < SUMMARY_POOL {
                candidates.push((score, short));
            } else if let Some(weakest) = candidates
                .iter_mut()
                .min_by_key(|(q, s)| (*q, std::cmp::Reverse(s.offset)))
            {
                if score > weakest.0 {
                    *weakest = (score, short);
                }
            }
        }
    }
    check(cancel)?;
    // Reward coverage of recurring terms. Once quoted, a word no longer
    // increases another candidate's score.
    let mut seen = HashSet::new();
    let mut distinct = HashSet::new();
    let mut summary = Vec::new();
    while summary.len() < 4 && !candidates.is_empty() {
        let mut best = (0, 0);
        for (index, (score, s)) in candidates.iter().enumerate() {
            let mut rank = *score;
            distinct.clear();
            for (_, word) in words(s.text) {
                fold(word, &mut key);
                if let Some((term, (count, _))) = keywords.0.get_key_value(&key) {
                    if !seen.contains(term) && distinct.insert(term) {
                        rank += (*count).min(4) - 1;
                    }
                }
            }
            if rank > best.1 {
                best = (index, rank);
            }
        }
        let (_, s) = candidates.remove(best.0);
        for (_, word) in words(s.text) {
            fold(word, &mut key);
            if let Some((term, _)) = keywords.0.get_key_value(&key) {
                seen.insert(term);
            }
        }
        summary.push(s.span());
    }
    summary.sort_unstable_by_key(|s| s.start);
    Ok(Insights {
        summary,
        dates: days.ranked(),
        organizations: orgs.ranked(),
        keywords: keywords.ranked(),
    })
}

// Expand common inflections and question vocabulary without rewriting quotes.
fn normalized(word: &str) -> &str {
    match word {
        "paid" | "pay" | "payments" | "payable" => "payment",
        "deadline" | "deadlines" => "due",
        "approved" | "approves" | "approval" => "approve",
        "signed" | "signs" | "signing" => "sign",
        "started" | "starts" => "start",
        "ended" | "ends" => "end",
        "expires" | "expiry" | "expiration" | "expired" => "expire",
        "invoices" => "invoice",
        "contracts" => "contract",
        "projects" => "project",
        "costs" => "cost",
        "zahlungen" | "bezahlt" => "zahlung",
        "falligkeit" | "fallige" => "fallig",
        "genehmigte" | "genehmigt" => "genehmigen",
        "unterzeichnete" | "unterzeichnet" => "unterzeichnen",
        "paiements" | "paye" => "paiement",
        "approuve" | "approuvee" => "approuver",
        "signe" | "signee" => "signer",
        "pagos" | "pagado" => "pago",
        "vencimiento" | "vence" | "vencera" => "vencer",
        "aprobo" | "aprobado" | "aprobada" => "aprobar",
        "firmo" | "firmado" | "firmada" => "firmar",
        "odemesi" | "odemeler" | "odemeyi" | "odemenin" | "odeme" | "odenecek" | "odendi" => {
            "odeme"
        }
        "vadesi" => "vade",
        "tarihi" | "tarihte" | "tarihinde" => "tarih",
        "sozlesmeyi" | "sozlesmesi" | "sozlesmenin" => "sozlesme",
        "projeyi" | "projesi" | "projenin" => "proje",
        "faturayi" | "faturasi" | "faturanin" => "fatura",
        "onayladi" | "onaylandi" => "onay",
        "imzaladi" | "imzalandi" => "imza",
        _ => word,
    }
}

#[derive(Default)]
enum Intent {
    When,
    NameOrPlace,
    Amount,
    #[default]
    General,
}

#[derive(Default)]
struct Query {
    terms: HashMap<String, u32>,
    required: u32,
    intent: Intent,
}

impl Query {
    fn parse(question: &str) -> Result<Self, String> {
        if question.len() > 4096 {
            return Err("Please shorten the question.".into());
        }
        let mut q = Self::default();
        let mut key = String::new();
        for (i, raw) in words(question) {
            fold(raw, &mut key);
            match key.as_str() {
                "when" | "wann" | "quand" | "cuando" | "zaman" | "date" | "datum" | "fecha"
                | "tarihi" | "tarihte" => {
                    q.intent = Intent::When;
                    continue;
                }
                "how" | "wie" | "ne" => continue,
                "many" | "much" | "viel" | "viele" | "combien" | "cuanto" | "cuantos"
                | "cuanta" | "cuantas" | "kac" | "kadar" => {
                    q.intent = Intent::Amount;
                    continue;
                }
                "who" | "where" | "wer" | "wo" | "qui" | "quien" | "donde" | "kim" | "nerede"
                | "nereye" => {
                    q.intent = Intent::NameOrPlace;
                    continue;
                }
                _ => {}
            }
            let word = normalized(&key);
            if STOP.contains(word) || q.terms.contains_key(word) {
                continue;
            }
            if q.terms.len() >= 32 {
                return Err("Please shorten the question.".into());
            }
            let bit = 1u32 << q.terms.len();
            // Protect names, invoice IDs and quantities from partial matches.
            if word.chars().any(|c| c.is_ascii_digit())
                || (i > 0 && raw.starts_with(char::is_uppercase))
            {
                q.required |= bit;
            }
            q.terms.insert(word.to_owned(), bit);
        }
        if question
            .split_whitespace()
            .any(|w| matches!(w, "Où" | "où" | "OÙ"))
        {
            q.intent = Intent::NameOrPlace;
        }
        Ok(q)
    }

    fn rank<'a>(&self, mut s: Sentence<'a>, key: &mut String) -> Option<(Sentence<'a>, f32)> {
        if s.text
            .trim_end_matches(['"', '”', '»', '\''])
            .ends_with('?')
        {
            return None;
        }
        if s.text.len() > EXCERPT {
            // Recheck every condition on the actual quote, never on context
            // outside the returned byte range.
            let (at, _) = words(s.text).find(|(_, w)| {
                fold(w, key);
                self.terms.contains_key(normalized(key))
            })?;
            s = excerpt(s, at);
        }
        let mut mask = 0;
        let mut other = false;
        let mut name = false;
        let mut number = false;
        let mut time = false;
        let mut duration = false;
        let mut length = 0usize;
        for (i, raw) in words(s.text) {
            length += 1;
            fold(raw, key);
            let word = normalized(key);
            if let Some(bit) = self.terms.get(word) {
                mask |= *bit;
            } else if !STOP.contains(word) {
                other = true;
                match self.intent {
                    Intent::When => {
                        number |= raw.starts_with(|c: char| c.is_ascii_digit());
                        duration |= matches!(
                            word,
                            "days"
                                | "weeks"
                                | "months"
                                | "tagen"
                                | "wochen"
                                | "monaten"
                                | "jours"
                                | "semaines"
                                | "mois"
                                | "dias"
                                | "semanas"
                                | "meses"
                                | "gun"
                                | "hafta"
                                | "ay"
                        );
                        time |= TIME_WORDS.contains(word)
                            || (raw.len() == 4
                                && raw.parse::<u16>().is_ok_and(|y| (1800..=2199).contains(&y))
                                && !s.text[..i].ends_with(['-', '/', '.', '$', '€', '£', '₺'])
                                && !s.text[i + raw.len()..].starts_with(['-', '/']));
                    }
                    Intent::NameOrPlace => {
                        name |= raw.starts_with(char::is_uppercase)
                            && !TIME_WORDS.contains(word)
                            && month_number(word).is_none()
                    }
                    Intent::Amount => number |= raw.chars().any(|c| c.is_ascii_digit()),
                    Intent::General => {}
                }
            }
        }
        let hits = mask.count_ones();
        let n = self.terms.len() as u32;
        if !other || hits * 3 < n * 2 || mask & self.required != self.required {
            return None;
        }
        let bonus = match self.intent {
            Intent::When if dates(s.text).next().is_some() => 0.16,
            Intent::When if time || (duration && number) => 0.08,
            Intent::Amount if number => 0.14,
            Intent::NameOrPlace if name => 0.12,
            Intent::General => 0.08,
            _ => return None,
        };
        let coverage = hits as f32 / n as f32;
        let brevity = 1.0 / (1.0 + length.saturating_sub(10) as f32 / 16.0);
        Some((s, 0.76 * coverage + bonus + 0.08 * brevity))
    }
}

pub(super) fn answer<'a>(
    passages: impl Iterator<Item = Passage<'a>>,
    question: &str,
    cancel: &AtomicBool,
) -> Result<Vec<(Span, f32)>, String> {
    check(cancel)?;
    let q = Query::parse(question)?;
    if q.terms.is_empty() {
        return Ok(Vec::new());
    }
    let mut best: Vec<(Sentence<'_>, f32)> = Vec::with_capacity(3);
    let mut key = String::new();
    for p in passages {
        check(cancel)?;
        for s in sentences(p) {
            if let Some((quote, score)) = q.rank(s, &mut key) {
                if best.iter().any(|(prev, _)| prev.text == quote.text) {
                    continue;
                }
                let i = best.partition_point(|(_, v)| *v >= score);
                if i < 3 {
                    if best.len() == 3 {
                        best.pop();
                    }
                    best.insert(i, (quote, score));
                }
            }
        }
    }
    check(cancel)?;
    Ok(best
        .into_iter()
        .map(|(s, score)| (s.span(), score))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    static RUN: AtomicBool = AtomicBool::new(false);
    fn passages(text: &str) -> impl Iterator<Item = Passage<'_>> {
        let mut offset = 0;
        text.split('\n').map(move |line| {
            let p = Passage { text: line, offset };
            offset += line.len() + 1;
            p
        })
    }
    fn quotes<'a>(text: &'a str, q: &str) -> Vec<&'a str> {
        let rows = answer(passages(text), q, &RUN).unwrap();
        assert!(rows.iter().all(|(_, s)| (0.0..=1.0).contains(s)));
        assert!(rows.windows(2).all(|p| p[0].1 >= p[1].1));
        rows.iter().map(|(s, _)| &text[s.start..s.end]).collect()
    }

    #[test]
    fn cites_the_exact_sentence_and_date_in_each_language() {
        for (question, expected, day) in [
            (
                "When is the payment due?",
                "Payment is due on February 29, 2028.",
                "February 29, 2028",
            ),
            (
                "Wann ist die Zahlung fällig?",
                "Die Zahlung ist am 21. März 2026 fällig.",
                "21. März 2026",
            ),
            (
                "Quand le paiement est-il dû ?",
                "Le paiement est dû le 1er août 2026.",
                "1er août 2026",
            ),
            (
                "¿Cuándo vence el pago?",
                "El pago vence el 5 de junio de 2027.",
                "5 de junio de 2027",
            ),
            (
                "ÖDEME NE ZAMAN YAPILACAK?",
                "Ödeme 12 Mayıs 2027 tarihinde yapılacak.",
                "12 Mayıs 2027",
            ),
        ] {
            let text = format!("Önsöz 🐱\n {question}  {expected} Next line.");
            assert_eq!(quotes(&text, question), [expected], "{question}");
            let r = analyze(passages(&text), &RUN).unwrap();
            assert_eq!(
                r.dates
                    .iter()
                    .map(|s| &text[s.start..s.end])
                    .collect::<Vec<_>>(),
                [day]
            );
        }
    }

    #[test]
    fn checks_calendar_and_organization_boundaries() {
        let text="Résumé 📋\nThe Acme GmbH contract begins 2026-04-30.\nTuna A.Ş. filed on 31/12/2028.\nBad dates 2026-02-29, 31/04/2026, 2027-13-02.";
        let r = analyze(passages(text), &RUN).unwrap();
        let fields = |v: Vec<Span>| {
            v.into_iter()
                .map(|s| &text[s.start..s.end])
                .collect::<Vec<_>>()
        };
        assert_eq!(fields(r.organizations), ["Acme GmbH", "Tuna A.Ş"]);
        assert_eq!(fields(r.dates), ["2026-04-30", "31/12/2028"]);
        assert!(fields(r.keywords).contains(&"Résumé"));
    }

    #[test]
    fn avoids_cross_passage_facts_and_unsupported_answers() {
        let text="When is the payment due? Payment is due soon.\nAn unrelated event occurred on 2028-04-09.\nPayment 2028-03-11.\nInvoice 123 is due on 2028-11-01.";
        for question in [
            "When is the payment due?",
            "Who approved the payment?",
            "When is invoice 124 due?",
            "What is it?",
        ] {
            assert!(quotes(text, question).is_empty(), "{question}");
        }
    }

    #[test]
    fn keeps_project_names_and_time_evidence_in_the_same_quote() {
        let text = "Zeynep approved Project Orion. Payment is due in 14. The report date is 2028-07-21.\nPayment due 2027-02-29.\nPayment due Friday.";
        assert!(quotes(text, "Who approved Project Vega?").is_empty());
        assert_eq!(
            quotes(text, "When is payment due?"),
            ["Payment due Friday."]
        );
    }

    #[test]
    fn recognizes_decomposed_accents_and_legal_forms() {
        let text = "Acme, Inc. signed on 21 Ma\u{308}rz 2027.\nKuzey Bankası signed 2027-05/22.";
        let r = analyze(passages(text), &RUN).unwrap();
        assert_eq!(r.dates.len(), 1);
        assert_eq!(
            &text[r.dates[0].start..r.dates[0].end],
            "21 Ma\u{308}rz 2027"
        );
        assert_eq!(
            r.organizations
                .iter()
                .map(|s| &text[s.start..s.end])
                .collect::<Vec<_>>(),
            ["Acme, Inc", "Kuzey Bankası"]
        );
    }

    #[test]
    fn ranks_and_deduplicates_supported_quotes() {
        let text="Ela approved the contract. The briefing took place in Paris. The budget is €20,000.\nEla approved the contract.";
        assert_eq!(
            quotes(text, "Who approved the contract?"),
            ["Ela approved the contract."]
        );
        assert_eq!(
            quotes(text, "Where was the briefing?"),
            ["The briefing took place in Paris."]
        );
        assert_eq!(
            quotes(text, "How much is the budget?"),
            ["The budget is €20,000."]
        );
        let dates="Payment due in 14 days.\nPayment due 2027-02-04.\nPayment due 2027-02-04.\nPayment due 2027-06-04.\nPayment due 2027-08-01.";
        assert_eq!(
            quotes(dates, "When is payment due?"),
            [
                "Payment due 2027-02-04.",
                "Payment due 2027-06-04.",
                "Payment due 2027-08-01."
            ]
        );
    }

    #[test]
    fn summary_and_answers_are_bounded_and_utf8_safe() {
        let text = format!(
            "{} Ödeme tarihi 21 Mart 2027.{}",
            "ğüş 🐈 ".repeat(200),
            (1..=25)
                .map(|i| format!("\nProduct{i} GmbH announced a new contract on 2027-02-{i:02}."))
                .collect::<String>()
        );
        let r = analyze(passages(&text), &RUN).unwrap();
        assert_eq!(r.summary.len(), 4);
        assert_eq!(r.dates.len(), 10);
        assert_eq!(r.organizations.len(), 10);
        assert_eq!(r.keywords.len(), 10);
        assert!(r
            .summary
            .iter()
            .all(|s| text[s.start..s.end].len() <= EXCERPT));
        assert!(r.summary.windows(2).all(|p| p[0].end <= p[1].start));
        let hits = quotes(&text, "Ödeme ne zaman?");
        assert!(hits[0].len() <= EXCERPT && hits[0].contains("Ödeme tarihi 21 Mart 2027."));
    }

    #[test]
    fn cancellation_also_stops_an_exhausted_iterator() {
        let cancelled = AtomicBool::new(true);
        assert!(analyze(std::iter::empty(), &cancelled).is_err());
        assert!(answer(std::iter::empty(), "Who signed?", &cancelled).is_err());
    }
}

//! Keep the smallest hashes of individual words and three-word sequences.
//! This bounds the comparison memory independently of the extracted length.
//! Only the query document and the current readers need a sketch.
use std::{
    collections::BTreeMap,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

const LIMIT: usize = 384;
#[derive(Default)]
struct Sample(BTreeMap<u64, Range<usize>>);
impl Sample {
    fn insert(&mut self, hash: u64, range: Range<usize>) {
        if self.0.len() == LIMIT && hash >= *self.0.last_key_value().unwrap().0 {
            return;
        }
        self.0.entry(hash).or_insert(range);
        if self.0.len() > LIMIT {
            self.0.pop_last();
        }
    }
    fn cutoff(&self) -> u64 {
        if self.0.len() < LIMIT {
            u64::MAX
        } else {
            *self.0.last_key_value().unwrap().0
        }
    }
    fn overlap(&self, candidate: &Self) -> (f32, usize, Option<Range<usize>>) {
        // Both sets must be complete below the same sampling threshold.
        let cut = self.cutoff().min(candidate.cutoff());
        let mut shared = 0;
        let mut first = None;
        let mut total = self.0.range(..=cut).count();
        for (key, range) in candidate.0.range(..=cut) {
            if self.0.contains_key(key) {
                shared += 1;
                if first
                    .as_ref()
                    .is_none_or(|v: &Range<usize>| range.start < v.start)
                {
                    first = Some(range.clone());
                }
            } else {
                total += 1;
            }
        }
        (shared as f32 / total.max(1) as f32, shared, first)
    }
}

#[derive(Default)]
pub(super) struct Fingerprint {
    words: Sample,
    sequences: Sample,
    count: usize,
    first_pair: [u64; 2],
}
impl Fingerprint {
    pub(super) fn new(text: &str, cancel: &AtomicBool) -> Option<Self> {
        let mut fp = Self::default();
        let mut previous = [(0u64, 0usize); 2];
        for (start, word) in text.unicode_word_indices() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mut hash = 14695981039346656037u64;
            let mut length = 0;
            for c in word.chars().flat_map(char::to_lowercase) {
                hash = (hash ^ c as u64).wrapping_mul(1099511628211);
                length += 1;
            }
            let end = start + word.len();
            if fp.count < 2 {
                fp.first_pair[fp.count] = hash;
            }
            if length >= 4 {
                fp.words.insert(hash, start..end);
            }
            if fp.count >= 2 {
                let tri = previous[0].0.rotate_left(43) ^ previous[1].0.rotate_left(21) ^ hash;
                fp.sequences.insert(tri, previous[0].1..end);
            }
            previous = [previous[1], (hash, start)];
            fp.count += 1;
        }
        Some(fp)
    }
    pub(super) fn compare(
        &self,
        text: &str,
        cancel: &AtomicBool,
    ) -> Option<(Range<usize>, f32, bool)> {
        let other = Self::new(text, cancel)?;
        if self.count < 3
            && self.count > 0
            && self.count == other.count
            && self.first_pair == other.first_pair
        {
            return Some((0..text.len(), 1.0, true));
        }
        let (tri, _, sequence) = self.sequences.overlap(&other.sequences);
        let (terms, count, word) = self.words.overlap(&other.words);
        let relative_length =
            self.count.min(other.count) as f32 / self.count.max(other.count).max(1) as f32;
        let similar = relative_length >= 0.70
            && (tri >= 0.55 || (terms >= 0.88 && count >= 5 && tri >= 0.23));
        let score = if similar {
            0.85 + 0.15 * tri
        } else if (count >= 2 && terms >= 0.18) || tri >= 0.12 {
            0.30 + 0.48 * terms + 0.06 * tri
        } else {
            return None;
        };
        Some((sequence.or(word)?, score, similar))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_comparison_distinguishes_a_shared_topic_from_similar_wording() {
        let c = AtomicBool::new(false);
        let seed="The Project budget for travel expenses was approved in Berlin by the finance department last Thursday";
        let fp = Fingerprint::new(seed, &c).unwrap();
        let title = Fingerprint::new("car maintenance", &c).unwrap();
        assert!(title.compare("Car maintenance!", &c).unwrap().2);
        assert!(title.compare("vehicle maintenance", &c).is_none());
        let similar = seed.replace("Thursday", "Friday");
        let (r, _, same) = fp.compare(&similar, &c).unwrap();
        assert!(same);
        assert_eq!(&similar[r], "The Project budget");
        assert!(
            !fp.compare(
                "Travel expenses budget in the finance report for a conference in Munich",
                &c
            )
            .unwrap()
            .2
        );
        assert!(fp
            .compare("The orchard produces three varieties of fruit", &c)
            .is_none());
        let s = (0..10000).map(|i| format!("word{i} ")).collect::<String>();
        let long = Fingerprint::new(&s, &c).unwrap();
        assert_eq!(long.words.0.len(), LIMIT);
        assert_eq!(long.sequences.0.len(), LIMIT);
        assert!(long.compare(&s, &c).unwrap().2);
        c.store(true, Ordering::Relaxed);
        assert!(long.compare(&s, &c).is_none());
    }
}

//! Hash raw bytes only for repeated sizes. Retain a bounded word fingerprint
//! per document for revision detection, never its contents.
use crate::document::check;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::atomic::AtomicBool,
};
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

const CHUNK: usize = 128 * 1024;
const MAX_DOCUMENTS: usize = 256;
const SHORT: usize = 32;
const SAMPLE: usize = 256;

#[derive(Debug, serde::Serialize)]
pub(super) struct Group {
    pub kind: &'static str,
    pub files: Vec<usize>,
    pub score: f32,
}

pub(super) struct Detector {
    repeated: HashMap<u64, bool>,
    bytes: HashMap<[u8; 32], Vec<usize>>,
    documents: BTreeMap<usize, Sketch>,
    buffer: Vec<u8>,
}

impl Detector {
    pub(super) fn new(sizes: &[u64]) -> Self {
        let mut repeated = HashMap::new();
        for size in sizes {
            repeated
                .entry(*size)
                .and_modify(|v| *v = true)
                .or_insert(false);
        }
        Self {
            repeated,
            bytes: HashMap::new(),
            documents: BTreeMap::new(),
            buffer: Vec::new(),
        }
    }

    pub(super) fn needs_hash(&self, size: u64) -> bool {
        self.repeated.get(&size) == Some(&true)
    }

    pub(super) fn add(
        &mut self,
        index: usize,
        file: Option<&File>,
        text: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        check(cancel)?;
        let sketch = match text {
            Some(text) => Sketch::read(text, cancel)?,
            None => None,
        };
        if sketch.is_some() && self.documents.len() >= MAX_DOCUMENTS {
            return Err(format!(
                "Compare up to {MAX_DOCUMENTS} documents at a time."
            ));
        }
        if let Some(file) = file {
            let meta = file.metadata().map_err(|e| e.to_string())?;
            if meta.is_file() && self.needs_hash(meta.len()) {
                self.buffer.resize(CHUNK, 0);
                let digest = digest(file, &meta, &mut self.buffer, cancel)?;
                self.bytes.entry(digest).or_default().push(index);
            }
        }
        if let Some(sketch) = sketch {
            self.documents.insert(index, sketch);
        }
        Ok(())
    }

    pub(super) fn finish(mut self, cancel: &AtomicBool) -> Result<Vec<Group>, String> {
        check(cancel)?;
        let mut groups = Vec::new();
        for mut files in self.bytes.into_values().filter(|files| files.len() >= 2) {
            check(cancel)?;
            files.sort_unstable();
            // Represent each byte-identical group once in a revision family.
            let mut representative = None;
            for index in &files {
                if let Some(sketch) = self.documents.remove(index) {
                    representative.get_or_insert((*index, sketch));
                }
            }
            if let Some((index, sketch)) = representative {
                self.documents.insert(index, sketch);
            }
            groups.push(Group {
                kind: "exact",
                files,
                score: 1.0,
            });
        }
        groups.sort_unstable_by_key(|g| g.files[0]);

        // Only the bounded text set enters this pass. Require every pair to
        // qualify so chains of edits cannot join unrelated endpoints.
        let mut revisions: Vec<Group> = Vec::new();
        for (&index, sketch) in &self.documents {
            check(cancel)?;
            let mut best = None;
            let mut strongest = 0.0;
            for (i, group) in revisions.iter().enumerate() {
                let mut weakest = 1.0f32;
                for id in &group.files {
                    weakest = weakest.min(sketch.score(&self.documents[id]));
                    if weakest <= strongest {
                        break;
                    }
                }
                if weakest > strongest {
                    strongest = weakest;
                    best = Some(i);
                }
            }
            if let Some(i) = best {
                let group = &mut revisions[i];
                group.files.push(index);
                group.score = group.score.min(strongest);
            } else {
                revisions.push(Group {
                    kind: "similar",
                    files: vec![index],
                    score: 1.0,
                });
            }
        }
        groups.extend(revisions.into_iter().filter(|g| g.files.len() >= 2));
        Ok(groups)
    }
}

// Use the caller's already-opened handle and restore its cursor, including
// after a failed or cancelled read. Never follow the path a second time.
fn digest(
    mut file: &File,
    meta: &std::fs::Metadata,
    buffer: &mut [u8],
    cancel: &AtomicBool,
) -> Result<[u8; 32], String> {
    let start = file.stream_position().map_err(|e| e.to_string())?;
    let result = (|| {
        file.rewind().map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut remaining = meta.len();
        while remaining != 0 {
            check(cancel)?;
            let n = remaining.min(buffer.len() as u64) as usize;
            file.read_exact(&mut buffer[..n])
                .map_err(|e| e.to_string())?;
            hash.update(&buffer[..n]);
            remaining -= n as u64;
        }
        check(cancel)?;
        let after = file.metadata().map_err(|e| e.to_string())?;
        if after.len() != meta.len()
            || after.modified().ok() != meta.modified().ok()
            || file.read(&mut buffer[..1]).map_err(|e| e.to_string())? != 0
        {
            return Err("File changed during duplicate analysis.".into());
        }
        Ok(hash.finalize().into())
    })();
    file.seek(SeekFrom::Start(start))
        .map_err(|e| e.to_string())?;
    result
}

struct Sketch {
    count: usize,
    words: Vec<u64>,
    triples: Vec<u64>,
}

impl Sketch {
    fn read(text: &str, cancel: &AtomicBool) -> Result<Option<Self>, String> {
        let mut words = Vec::with_capacity(SHORT);
        let mut sample = BTreeSet::new();
        let mut prev = [0u64; 2];
        let mut count = 0;
        // Normalize while streaming, including very long unbroken words.
        let mut word = None;
        let mut after_i = false;
        for (i, ch) in text.chars().chain(std::iter::once('\0')).enumerate() {
            if i % 4096 == 0 {
                check(cancel)?;
            }
            if ch.is_alphanumeric() || (word.is_some() && !ch.is_ascii() && is_combining_mark(ch)) {
                let hash = word.get_or_insert(0xcbf29ce484222325u64);
                let mut mix = |lower: char| {
                    // Treat Turkish İ (including decomposed I + dot) as i.
                    if lower == '\u{307}' && after_i {
                        return;
                    }
                    *hash = (*hash ^ lower as u64).wrapping_mul(0x100000001b3);
                    after_i = lower == 'i';
                };
                if ch.is_ascii() {
                    mix(ch.to_ascii_lowercase());
                } else {
                    decompose_canonical(ch, |c| c.to_lowercase().for_each(&mut mix));
                }
            } else if let Some(hash) = word.take() {
                after_i = false;
                if count < SHORT {
                    words.push(hash);
                }
                if count >= 2 {
                    let triple = prev[0].rotate_left(43) ^ prev[1].rotate_left(21) ^ hash;
                    if sample.len() < SAMPLE || sample.last().is_some_and(|&max| triple < max) {
                        sample.insert(triple);
                        if sample.len() > SAMPLE {
                            sample.pop_last();
                        }
                    }
                }
                prev = [prev[1], hash];
                count += 1;
            }
        }
        Ok((count > 0).then(|| Self {
            count,
            words,
            triples: sample.into_iter().collect(),
        }))
    }

    fn score(&self, other: &Self) -> f32 {
        let longer = self.count.max(other.count);
        let shorter = self.count.min(other.count);
        if shorter * 4 < longer * 3 {
            return 0.0;
        }
        if longer <= SHORT {
            let edits = distance(&self.words, &other.words);
            if edits <= longer / 5 || (edits == 1 && longer == 4) {
                return 1.0 - edits as f32 / longer as f32;
            }
            return 0.0;
        }

        // Compare the same hash range in both bottom-k samples. Dice overlap
        // rewards shared sequences rather than isolated topical keywords.
        let ceiling = |v: &[u64]| {
            if v.len() == SAMPLE {
                v[SAMPLE - 1]
            } else {
                u64::MAX
            }
        };
        let high = ceiling(&self.triples).min(ceiling(&other.triples));
        let a = &self.triples[..self.triples.partition_point(|&v| v <= high)];
        let b = &other.triples[..other.triples.partition_point(|&v| v <= high)];
        let (mut i, mut j, mut shared) = (0, 0, 0);
        while i < a.len() && j < b.len() {
            match a[i].cmp(&b[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    shared += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
        if shared * 5 >= (a.len() + b.len()) * 2 {
            2.0 * shared as f32 / (a.len() + b.len()) as f32
        } else {
            0.0
        }
    }
}

// A single changed word disrupts up to three triples. For short documents
// compare their word order directly, using only one row of edit distances.
fn distance(a: &[u64], b: &[u64]) -> usize {
    let mut row: [usize; SHORT + 1] = std::array::from_fn(|i| i);
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != y)).min(above.min(row[j]) + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn file(bytes: &[u8]) -> File {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    fn analyze(texts: &[&str]) -> Vec<Group> {
        let cancel = AtomicBool::new(false);
        let mut detector = Detector::new(&[]);
        for (i, text) in texts.iter().enumerate() {
            detector.add(i, None, Some(text), &cancel).unwrap();
        }
        detector.finish(&cancel).unwrap()
    }

    #[test]
    fn hashes_only_repeated_sizes_including_empty_files() {
        let cancel = AtomicBool::new(false);
        let mut detector = Detector::new(&[0, 0, 1, 8]);
        assert!(detector.needs_hash(0));
        assert!(!detector.needs_hash(1));
        assert!(!detector.needs_hash(4));
        detector.add(6, Some(&file(b"x")), None, &cancel).unwrap();
        assert!(detector.buffer.is_empty());
        detector.add(3, Some(&file(b"")), None, &cancel).unwrap();
        detector.add(1, Some(&file(b"")), None, &cancel).unwrap();
        detector.add(7, None, None, &cancel).unwrap();
        let groups = detector.finish(&cancel).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].kind, "exact");
        assert_eq!(groups[0].files, [1, 3]);
        assert_eq!(groups[0].score, 1.0);
    }

    #[test]
    fn compares_all_binary_chunks_and_preserves_positions() {
        let cancel = AtomicBool::new(false);
        let mut data = vec![0xff; 2 * CHUNK + 1];
        let mut detector = Detector::new(&[data.len() as u64; 4]);
        let mut a = file(&data);
        a.seek(SeekFrom::Start(3)).unwrap();
        detector.add(8, Some(&a), None, &cancel).unwrap();
        assert_eq!(a.stream_position().unwrap(), 3);
        detector.add(2, Some(&file(&data)), None, &cancel).unwrap();
        data[2 * CHUNK] = 0;
        detector.add(9, Some(&file(&data)), None, &cancel).unwrap();
        data[2 * CHUNK] = 0xff;
        data[0] = 0;
        detector.add(5, Some(&file(&data)), None, &cancel).unwrap();
        let groups = detector.finish(&cancel).unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files, [2, 8]);
    }

    #[test]
    fn reports_exact_copies_once_and_one_representative_in_revisions() {
        let cancel = AtomicBool::new(false);
        let mut detector = Detector::new(&[3, 3, 3]);
        let draft = "signed expenses for the second quarter";
        detector
            .add(5, Some(&file(b"one")), Some(draft), &cancel)
            .unwrap();
        detector.add(2, Some(&file(b"one")), None, &cancel).unwrap();
        detector
            .add(
                3,
                Some(&file(b"two")),
                Some("signed expenses for the third quarter"),
                &cancel,
            )
            .unwrap();
        let groups = detector.finish(&cancel).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].kind, "exact");
        assert_eq!(groups[0].files, [2, 5]);
        assert_eq!(groups[1].kind, "similar");
        // Only index 5 actually supplied text. Index 2 may have an unsupported extension.
        assert_eq!(groups[1].files, [3, 5]);
        assert!((0.8..1.0).contains(&groups[1].score));
    }

    #[test]
    fn unicode_case_punctuation_and_canonical_forms_are_normalized() {
        let groups = analyze(&[
            "İzmir été ÜBER mañana 日本語",
            "I\u{307}ZMİR  e\u{301}te\u{301}  über, mañana. 日本語",
            "unrelated text today",
            "   ",
            "!",
        ]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files, [0, 1]);
        assert_eq!(groups[0].score, 1.0);
    }

    #[test]
    fn short_edits_do_not_chain_or_merge_by_topic() {
        let groups = analyze(&[
            "The red folder is missing",
            "The blue folder is missing",
            "The blue folder is archived",
            "Missing folder with red archive",
        ]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files, [0, 1]);
        assert!(analyze(&["first invoice", "second invoice"]).is_empty());
        assert_eq!(
            analyze(&["the contract was signed today", "the contract was signed"])[0].files,
            [0, 1]
        );
    }

    #[test]
    fn bounded_samples_preserve_long_edits_and_reject_reordered_words() {
        let words: Vec<_> = (0..5000).map(|i| format!("word{i}")).collect();
        let draft = words.join(" ");
        let edited = draft.replace("word1000 ", "edited passage here ");
        let reverse = words.into_iter().rev().collect::<Vec<_>>().join(" ");
        let sketch = Sketch::read(&draft, &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert_eq!(sketch.triples.len(), SAMPLE);
        assert_eq!(sketch.words.len(), SHORT);
        let groups = analyze(&[&draft, &edited, &reverse]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files, [0, 1]);
        assert!(groups[0].score > 0.95);
    }

    #[test]
    fn exact_only_items_do_not_consume_document_slots() {
        let cancel = AtomicBool::new(false);
        let mut detector = Detector::new(&[]);
        for i in 0..MAX_DOCUMENTS {
            detector.add(i, None, Some("same"), &cancel).unwrap();
        }
        assert!(detector
            .add(MAX_DOCUMENTS, None, Some("more"), &cancel)
            .is_err());
        detector.add(MAX_DOCUMENTS, None, None, &cancel).unwrap();
        assert_eq!(
            detector.finish(&cancel).unwrap()[0].files.len(),
            MAX_DOCUMENTS
        );
    }

    #[test]
    fn cancellation_aborts_reads_and_finish_without_partial_results() {
        let cancel = AtomicBool::new(true);
        let mut detector = Detector::new(&[4, 4]);
        let mut f = file(b"data");
        assert!(digest(&f, &f.metadata().unwrap(), &mut [0; 16], &cancel).is_err());
        assert_eq!(f.stream_position().unwrap(), 4);
        assert!(detector.add(0, Some(&f), None, &cancel).is_err());
        assert!(detector.add(1, None, Some("data"), &cancel).is_err());
        assert!(detector.finish(&cancel).is_err());
    }
}

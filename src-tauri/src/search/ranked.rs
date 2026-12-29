//! A smaller explicit limit on a ranked search means the best matches, even
//! when the strongest document appears at the very end of the walk.
use super::FileEntry;
use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashSet},
};

struct Candidate(FileEntry);

impl Candidate {
    fn score(&self) -> f32 {
        // In a Match Any search, metadata alone can qualify an unscored row.
        self.0
            .matches
            .as_ref()
            .and_then(|m| m.similarity)
            .unwrap_or_default()
    }
}

// BinaryHeap keeps the greatest item at its root. Make that the weakest
// score, breaking ties on name and path independently of traversal order.
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score()
            .total_cmp(&self.score())
            .then_with(|| self.0.name.cmp(&other.0.name))
            .then_with(|| self.0.path.cmp(&other.0.path))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Candidate {}

pub(super) struct TopK {
    limit: usize,
    heap: BinaryHeap<Candidate>,
    paths: HashSet<Box<str>>,
    truncated: bool,
    changed: bool,
}

impl TopK {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: BinaryHeap::new(),
            paths: HashSet::new(),
            truncated: false,
            changed: false,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.heap.len()
    }

    pub(super) fn truncated(&self) -> bool {
        self.truncated
    }

    // Borrow a small snapshot for the UI. Never clone a large heap or
    // duplicate the paths and excerpts of the current winners.
    pub(super) fn preview(&mut self) -> Option<Vec<&FileEntry>> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        const VISIBLE: usize = 8;
        let mut best = BinaryHeap::with_capacity(VISIBLE);
        for row in &self.heap {
            if best.len() < VISIBLE {
                best.push(row);
            } else if row < *best.peek().unwrap() {
                *best.peek_mut().unwrap() = row;
            }
        }
        Some(best.into_sorted_vec().into_iter().map(|r| &r.0).collect())
    }

    pub(super) fn push(&mut self, file: FileEntry, remember: bool) {
        // Only overlapping roots and lossy display names need a second copy of
        // the path. Once evicted, a repeated candidate cannot beat the cutoff.
        if remember && self.paths.contains(file.path.as_str()) {
            return;
        }
        let candidate = Candidate(file);
        if self.heap.len() == self.limit {
            self.truncated = true;
            let mut worst = self.heap.peek_mut().unwrap();
            if candidate >= *worst {
                return;
            }
            self.paths.remove(worst.0.path.as_str());
            if remember {
                self.paths.insert(candidate.0.path.as_str().into());
            }
            *worst = candidate;
        } else {
            if remember {
                self.paths.insert(candidate.0.path.as_str().into());
            }
            self.heap.push(candidate);
        }
        self.changed = true;
    }

    pub(super) fn sorted(self) -> impl Iterator<Item = FileEntry> {
        self.heap.into_sorted_vec().into_iter().map(|item| item.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{
        entry, run,
        tests::{collect, query},
        validate, Query, Rule, SearchEvent, MAX_RESULTS,
    };
    use std::{
        fs,
        path::Path,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    fn subset(root: &Path) -> Query {
        let mut q = query(root.to_string_lossy().into_owned());
        let mut paths = Vec::new();
        for (name, text) in [
            ("first.txt", "Expenses"),
            ("second.txt", "Frais de déplacement"),
            ("third.txt", "Travel expenses"),
            ("other.txt", "Orchard maintenance"),
        ] {
            let p = root.join(name);
            fs::write(&p, text).unwrap();
            paths.push(p.to_string_lossy().into_owned());
        }
        q.within = Some(paths);
        q.rules.push(Rule {
            field: "content".into(),
            op: "smart".into(),
            value: "travel expenses".into(),
        });
        q.result_limit = 2;
        q
    }

    #[test]
    fn ranked_subset_scans_past_the_limit_and_returns_best_first() {
        let d = tempfile::tempdir().unwrap();
        let mut q = subset(d.path());
        let (rows, done) = collect(q.clone());
        assert_eq!(done["scanned"], 4);
        assert_eq!(done["count"], 2);
        assert_eq!(done["limited"], true);
        assert_eq!(rows[0]["name"], "third.txt");
        assert_eq!(rows[1]["name"], "second.txt");
        assert!(done["warnings"][0]
            .as_str()
            .unwrap()
            .contains("multilingual keywords only"));
        q.result_limit = 3;
        assert_eq!(collect(q.clone()).1["limited"], false);
        q.live_preview = true;
        q.result_limit = 1;
        let (rows, done) = collect(q.clone());
        assert_eq!(rows[0]["name"], "first.txt");
        assert_eq!(done["scanned"], 1);
        assert_eq!(done["warnings"][0], "Keyword preview.");
        q.live_preview = false;
        q.rules[0].op = "semantic".into();
        assert!(q.ranked_limit());
        q.result_limit = MAX_RESULTS;
        assert!(!q.ranked_limit());
    }

    #[test]
    fn related_search_keeps_the_most_similar_document_across_overlapping_roots() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        let source = root.join("source.txt");
        let text = "The finance team reviewed the annual travel budget last week.";
        fs::write(&source, text).unwrap();
        fs::write(sub.join("copy.txt"), text).unwrap();
        fs::write(
            root.join("related.txt"),
            "Discuss the travel budget and finance team.",
        )
        .unwrap();
        let mut q = query(root.to_string_lossy().into_owned());
        q.related = Some(entry(&source, &source.metadata().unwrap()));
        q.roots.push(sub.to_string_lossy().into_owned());
        q.result_limit = 2;
        let (rows, done) = collect(q);
        assert_eq!(done["warnings"][0], "Using text similarity only.");
        assert_eq!(done["limited"], false);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], "copy.txt");
        assert_eq!(rows[1]["name"], "related.txt");
    }

    #[test]
    fn cancellation_still_emits_best_completed_rows_after_progress() {
        let d = tempfile::tempdir().unwrap();
        let q = subset(d.path());
        let matcher = validate(&q).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let mut delivered = 0;
        let mut stopped = false;
        run(q, matcher, stop.clone(), |event| match event {
            SearchEvent::Batch {
                rows: [],
                provisional,
                ..
            } => {
                let preview = provisional.unwrap();
                assert_eq!(preview.len(), 1);
                assert_eq!(preview[0].name, "first.txt");
                stop.store(true, Ordering::Relaxed);
            }
            SearchEvent::Batch { rows, source, .. } => {
                assert!(stop.load(Ordering::Relaxed));
                assert_eq!(source, "finished");
                delivered += rows.len();
            }
            SearchEvent::Done {
                count, cancelled, ..
            } => {
                assert_eq!(count, delivered);
                stopped = cancelled;
            }
        });
        assert!(stopped);
        assert_eq!(delivered, 1);
    }

    #[test]
    fn provisional_rows_are_bounded_sorted_and_replaced_by_final_winners() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().metadata().unwrap();
        let mut top = TopK::new(99);
        for i in (1..=100).rev() {
            top.push(entry(&dir.path().join(format!("{i:04}")), &meta), false);
        }
        let snapshot = top.preview().unwrap();
        assert_eq!(snapshot.len(), 8);
        assert_eq!(snapshot[0].name, "0001");
        assert_eq!(snapshot[7].name, "0008");
        assert!(top.preview().is_none());
        top.push(entry(&dir.path().join("0000"), &meta), false);
        assert_eq!(top.preview().unwrap()[0].name, "0000");
        assert_eq!(top.sorted().next().unwrap().name, "0000");
    }

    #[test]
    fn repeated_paths_and_ties_only_retain_the_winners() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().metadata().unwrap();
        let mut top = TopK::new(3);
        for i in (0..1000).rev() {
            let file = entry(&dir.path().join(format!("{i:04}.txt")), &meta);
            top.push(file.clone(), true);
            top.push(file, true);
            assert!(top.paths.len() <= 3);
            assert_eq!(top.paths.len(), top.len());
        }
        assert_eq!(
            top.sorted().map(|f| f.name).collect::<Vec<_>>(),
            ["0000.txt", "0001.txt", "0002.txt"]
        );
    }
}

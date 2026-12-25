//! Offline document ranking. The compact and precision packs share a vector
//! space. Cached int8 passages shortlist candidates for optional F32 reranking.
mod keywords;
pub(crate) mod pack;
mod similar;
use super::local::policy::Policy;
use keywords::Keywords;
#[cfg(test)]
pub(crate) use pack::install;
use pack::{Model, Vector, D, NAME, PRECISION_NAME};
use similar::Fingerprint;
use std::{
    ops::Range,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const RECORD: usize = D + 8;
const MIN_SCORE: f32 = 0.27;

pub(super) struct Meaning {
    model: Option<Arc<Model>>,
    precision: bool,
    query: Option<Vector>,
    keywords: Option<Keywords>,
    reference: Option<Fingerprint>,
}
impl std::fmt::Debug for Meaning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Meaning")
    }
}

pub(super) struct Hit {
    pub range: Range<usize>,
    pub score: f32,
    pub reason: &'static str,
    pub similar: bool,
}

impl Meaning {
    fn load(
        root: Option<&Path>,
        choice: &str,
        other: Option<&Self>,
        policy: &Policy,
    ) -> Result<Self, String> {
        let (model, precision) = if let Some(other) = other {
            (other.model.clone(), other.precision)
        } else if let Some(root) = root {
            let compact = root.join(NAME);
            let full = root.join(PRECISION_NAME);
            let precision = choice == "precision"
                || ((choice == "auto" || choice.is_empty())
                    && !compact.is_file()
                    && full.is_file());
            let path = if precision { full } else { compact };
            if path.is_file() {
                (Some(Model::load(&path, policy)?), precision)
            } else if !choice.is_empty() && choice != "auto" {
                return Err(
                    "The selected model is unavailable. Choose Automatic under Index & OCR.".into(),
                );
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };
        Ok(Self {
            model,
            precision,
            query: None,
            keywords: None,
            reference: None,
        })
    }

    pub(super) fn topic(
        root: Option<&Path>,
        text: &str,
        other: Option<&Self>,
        smart: bool,
        choice: &str,
        policy: &Policy,
    ) -> Result<Self, String> {
        if text.len() > 4096 {
            return Err("Shorten the topic to 4 KiB.".into());
        }
        let mut m = Self::load(root, choice, other, policy)?;
        if smart {
            m.keywords = Some(Keywords::new(text))
        } else if m.model.is_none() {
            return Err(
                "Install a multilingual pack under Index & OCR to search by meaning.".into(),
            );
        }
        m.query = m.model.as_ref().and_then(|model| model.embed(text));
        if m.query.is_none() && !smart {
            return Err("Enter a topic or a phrase to search by meaning.".into());
        }
        Ok(m)
    }

    pub(super) fn related(
        root: Option<&Path>,
        text: &str,
        choice: &str,
        policy: &Policy,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let mut m = Self::load(root, choice, None, policy)?;
        m.reference = Some(Fingerprint::new(text, cancel).ok_or("Search cancelled.")?);
        if let Some(model) = &m.model {
            // Cover the whole source without embedding every page just to
            // seed a query. Equal weight for each sampled section.
            let mut center = [0.; D];
            // Preserve short inputs intact. Splitting a title into sixteen
            // fragments would embed syllables instead of complete words.
            let step = text.len().div_ceil(16).max(1024);
            for at in (0..text.len()).step_by(step) {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Search cancelled.".into());
                }
                let start = text.ceil_char_boundary(at);
                let end = text.floor_char_boundary((at + 1024).min(text.len()));
                if let Some(v) = text.get(start..end).and_then(|part| model.embed(part)) {
                    for (x, y) in center.iter_mut().zip(v) {
                        *x += y;
                    }
                }
            }
            let norm = center.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0. {
                m.query = Some(center.map(|x| x / norm));
            }
        }
        Ok(m)
    }

    pub(super) fn can_compare_text(&self) -> bool {
        self.keywords.is_some() || self.reference.is_some()
    }

    pub(super) fn uses_vectors(&self) -> bool {
        self.query.is_some()
    }

    pub(super) fn passages(
        &self,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, &'static str> {
        let Some(model) = self.model.as_ref() else {
            return Ok(Vec::new());
        };
        let mut data = Vec::new();
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let mut remaining = line;
            while !remaining.is_empty() {
                if cancel.load(Ordering::Relaxed) {
                    return Err("cancelled");
                }
                let limit = remaining.floor_char_boundary(480);
                let end = if limit == remaining.len() {
                    limit
                } else {
                    remaining[..limit]
                        .rfind(char::is_whitespace)
                        .filter(|i| *i >= 240)
                        .unwrap_or(limit)
                };
                let chunk = &remaining[..end];
                let body = chunk.trim();
                if !body.is_empty() {
                    if data.len() >= RECORD * 16384 {
                        return Err("too large");
                    }
                    if let Some(v) = model.embed(body) {
                        let start = offset + chunk.len() - chunk.trim_start().len();
                        data.extend_from_slice(&(start as u32).to_le_bytes());
                        data.extend_from_slice(&((start + body.len()) as u32).to_le_bytes());
                        data.extend(v.iter().map(|x| (x * 127.).round() as i8 as u8));
                    }
                }
                offset += end;
                remaining = &remaining[end..];
            }
        }
        Ok(data)
    }
    fn closest(
        &self,
        data: &[u8],
        source: &str,
        cancel: &AtomicBool,
    ) -> Option<(Range<usize>, f32)> {
        let query = self.query.as_ref()?;
        let mut top = [(0.0f32, 0usize, 0usize); 4];
        let n = if self.precision { 4 } else { 1 };
        for row in data.as_chunks::<RECORD>().0 {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let (mut dot, mut norm) = (0., 0f32);
            for (x, y) in query.iter().zip(&row[8..]) {
                let value = *y as i8 as f32;
                dot += x * value;
                norm += value * value;
            }
            let score = dot / norm.sqrt();
            if !score.is_finite() || score < MIN_SCORE - 0.03 || score <= top[n - 1].0 {
                continue;
            }
            let start = u32::from_le_bytes(row[..4].try_into().unwrap()) as usize;
            let end = u32::from_le_bytes(row[4..8].try_into().unwrap()) as usize;
            if start >= end || source.get(start..end).is_none() {
                continue;
            }
            let pos = top[..n].partition_point(|t| t.0 >= score);
            top[pos..n].rotate_right(1);
            top[pos] = (score, start, end);
        }
        let mut best = None;
        let mut threshold = MIN_SCORE;
        for &(approx, start, end) in &top[..n] {
            if start == end {
                break;
            }
            let score = if self.precision {
                let v = self.model.as_ref()?.embed(&source[start..end])?;
                v.iter().zip(query).map(|(a, b)| a * b).sum()
            } else {
                approx
            };
            if score >= threshold {
                threshold = score;
                best = Some((start..end, score.min(1.)));
            }
        }
        best
    }

    pub(super) fn rank(&self, data: &[u8], source: &str, cancel: &AtomicBool) -> Option<Hit> {
        let vector = self.closest(data, source, cancel);
        if let Some(reference) = &self.reference {
            let lexical = reference.compare(source, cancel);
            if let Some((range, score, true)) = lexical {
                return Some(Hit {
                    range,
                    score,
                    reason: "Similar text",
                    similar: true,
                });
            }
            let semantic = vector
                .filter(|(_, s)| *s >= 0.38)
                .map(|(r, s)| (r, 0.82 * s));
            return lexical
                .map(|(r, s, _)| (r, s))
                .into_iter()
                .chain(semantic)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(range, score)| Hit {
                    range,
                    score,
                    reason: "Related",
                    similar: false,
                });
        }
        if let Some(keywords) = &self.keywords {
            if let Some((range, words)) = keywords.best(source, cancel) {
                let (score, reason) = match vector {
                    Some((_, s)) => (words + (1. - words) * s * 0.65, "Words + meaning"),
                    None => (words, "Keywords"),
                };
                return Some(Hit {
                    range,
                    score,
                    reason,
                    similar: false,
                });
            }
            return vector.map(|(range, s)| Hit {
                range,
                score: s * 0.84,
                reason: "Meaning",
                similar: false,
            });
        }
        vector.map(|(range, score)| Hit {
            range,
            score,
            reason: "Related",
            similar: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    #[test]
    fn rejects_unverified_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("bad.tappmodel");
        fs::write(&src, "invalid").unwrap();
        assert!(install(&src, &dir.path().join(NAME)).is_err());
        assert!(!dir.path().join(NAME).exists());
    }

    #[test]
    #[ignore = "requires TAPP_MODEL pointing to the official optional pack"]
    fn multilingual_model() {
        let dir = tempfile::tempdir().unwrap();
        let file = PathBuf::from(std::env::var_os("TAPP_MODEL").unwrap());
        install(&file, &dir.path().join(NAME)).unwrap();
        let cancel = AtomicBool::new(false);
        let mut hits = 0;
        for (query, related) in [
            (
                "car maintenance",
                "Automobile repairs and vehicle servicing",
            ),
            ("seyahat masrafları", "Uçak bileti ve otel faturaları"),
            ("Reisekosten", "Flugtickets und Hotelrechnungen"),
            ("dépenses de voyage", "Billets de train et frais de séjour"),
            ("gastos de viaje", "Reservas de hoteles y billetes de avión"),
        ] {
            let q = Meaning::topic(
                Some(dir.path()),
                query,
                None,
                false,
                "auto",
                &Policy::default(),
            )
            .unwrap();
            let score = |s: &str| {
                let v = q.model.as_ref().unwrap().embed(s).unwrap();
                let score = v
                    .iter()
                    .zip(q.query.unwrap())
                    .map(|(a, b)| a * b)
                    .sum::<f32>();
                let data = q.passages(s, &cancel).unwrap();
                let best = q.rank(&data, s, &cancel);
                if score > MIN_SCORE + 0.02 {
                    assert!(best.is_some());
                }
                score
            };
            let relevant = score(related);
            let unrelated = score("How to prune fruit trees in winter");
            eprintln!("{query} {relevant:?} unrelated {unrelated:?}");
            assert!(unrelated < MIN_SCORE);
            if relevant >= MIN_SCORE {
                hits += 1;
            }
        }
        assert_eq!(hits, 5);
    }
}

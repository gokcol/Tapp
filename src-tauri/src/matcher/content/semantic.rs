//! Offline passage retrieval with MinishLab's multilingual Model2Vec.
//! The optional pack contains only data. Keep the unigram table and common
//! tokens in RAM during a query. Read rarer vectors directly from the file.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::Manager;
use unicode_normalization::UnicodeNormalization;

const NAME: &str = "multilingual-v1.tappmodel";
const DIGEST: &str = "34d9fd5d041014f6850d1472b4e3d684f4874d25c5c4ac3d66e7901b4d22cb76";
const HEADER: usize = 4096;
const SLOTS: usize = 1 << 20;
const D: usize = 256;
const ROW: usize = D + 4;
const START: usize = HEADER + SLOTS * 16;
const COUNT: usize = 500353;
const LENGTH: u64 = (START + COUNT * ROW) as u64;
const COMMON: usize = 32768;
const RECORD: usize = D + 8;
const MIN_SCORE: f32 = 0.27;
type Vector = [f32; D];

fn path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|d| d.join(NAME))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn model_installed(app: tauri::AppHandle) -> Result<bool, String> {
    Ok(path(&app)?
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == LENGTH))
}

#[tauri::command]
pub(crate) async fn import_model(app: tauri::AppHandle, source: PathBuf) -> Result<(), String> {
    let destination = path(&app)?;
    tauri::async_runtime::spawn_blocking(move || install(&source, &destination))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

pub(crate) fn install(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::io::Error;
    if !source.is_absolute()
        || !source.symlink_metadata()?.is_file()
        || source.metadata()?.len() != LENGTH
    {
        return Err(Error::other(
            "Choose the Tapp Find multilingual v1 model pack.",
        ));
    }
    let mut file = File::open(source)?.take(LENGTH + 1);
    let dir = destination
        .parent()
        .ok_or_else(|| Error::other("Unavailable model folder."))?;
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("model-{}.tmp", std::process::id()));
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = (|| {
        let mut buf = vec![0; 128 * 1024];
        let mut hash = Sha256::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        if format!("{:x}", hash.finalize()) != DIGEST {
            return Err(Error::other(
                "Model verification failed. Download the official v1 model pack again.",
            ));
        }
        out.sync_all()?;
        drop(out);
        fs::rename(&temporary, destination)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

struct Model {
    table: Vec<u8>,
    file: Mutex<File>,
}
impl Model {
    fn load(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path)
            .map_err(|_| "Install the multilingual pack under Index & OCR to search by meaning.")?;
        let mut table = vec![0; START + ROW * COMMON];
        if file.metadata().map_err(|e| e.to_string())?.len() != LENGTH
            || file.read_exact(&mut table).is_err()
            || &table[..8] != b"TAPPMV01"
        {
            return Err("The local model pack is incomplete.".into());
        }
        Ok(Self {
            table,
            file: Mutex::new(file),
        })
    }
    fn token(&self, hash: u64) -> Option<(f32, u32)> {
        let mut slot = hash as usize & (SLOTS - 1);
        for _ in 0..128 {
            let pos = HEADER + slot * 16;
            let entry = &self.table[pos..pos + 16];
            let h = u64::from_le_bytes(entry[..8].try_into().unwrap());
            if h == 0 {
                return None;
            }
            if h == hash {
                return Some((
                    f32::from_le_bytes(entry[8..12].try_into().unwrap()),
                    u32::from_le_bytes(entry[12..16].try_into().unwrap()),
                ));
            }
            slot = (slot + 1) & (SLOTS - 1);
        }
        None
    }
    fn add(&self, id: u32, vector: &mut Vector) {
        let id = id as usize;
        if id <= 1 || id >= COUNT {
            return;
        }
        let pos = START + id * ROW;
        let mut raw = [0; ROW];
        let row = if id < COMMON {
            &self.table[pos..pos + ROW]
        } else {
            let mut f = self.file.lock().unwrap();
            if f.seek(SeekFrom::Start(pos as u64)).is_err() || f.read_exact(&mut raw).is_err() {
                return;
            }
            &raw[..]
        };
        let scale = f32::from_le_bytes(row[..4].try_into().unwrap());
        for (target, x) in vector.iter_mut().zip(&row[4..]) {
            *target += (*x as i8 as f32) * scale;
        }
    }
    // Highest-scoring segmentation under the packed unigram vocabulary.
    fn word(&self, word: &str, v: &mut Vector) {
        let mut text = String::from("▁");
        text.extend(word.nfkc().take(80));
        let mut best = vec![(f32::NEG_INFINITY, 0usize, 0u32); text.len() + 1];
        best[0].0 = 0.;
        for (i, c) in text.char_indices() {
            let prefix = best[i].0;
            let fallback = i + c.len_utf8();
            if prefix - 32. > best[fallback].0 {
                best[fallback] = (prefix - 32., i, 1);
            }
            let mut hash = 14695981039346656037u64;
            for (k, b) in text.as_bytes()[i..].iter().take(64).enumerate() {
                hash = (hash ^ (*b as u64)).wrapping_mul(1099511628211);
                let end = i + k + 1;
                if !text.is_char_boundary(end) {
                    continue;
                }
                if let Some((score, id)) = self.token(hash) {
                    if score + prefix > best[end].0 {
                        best[end] = (score + prefix, i, id);
                    }
                }
            }
        }
        let mut i = text.len();
        while i > 0 {
            let (_, start, token) = best[i];
            self.add(token, v);
            i = start;
        }
    }
    fn embed(&self, text: &str) -> Option<Vector> {
        let mut v = [0.; D];
        for word in text
            .split(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
            .filter(|s| !s.is_empty())
        {
            self.word(word, &mut v);
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm <= 0. || !norm.is_finite() {
            return None;
        }
        for x in &mut v {
            *x /= norm;
        }
        Some(v)
    }
}

pub(super) struct Meaning {
    model: Arc<Model>,
    query: Vector,
}
impl std::fmt::Debug for Meaning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Meaning")
    }
}
impl Meaning {
    pub(super) fn new(root: &Path, text: &str, other: Option<&Self>) -> Result<Self, String> {
        if text.len() > 4096 {
            return Err("Shorten the meaning query to 4 KiB.".into());
        }
        let model = if let Some(other) = other {
            other.model.clone()
        } else {
            Arc::new(Model::load(&root.join(NAME))?)
        };
        let query = model
            .embed(text)
            .ok_or("Enter a topic or a phrase to search by meaning.")?;
        Ok(Self { model, query })
    }

    pub(super) fn passages(
        &self,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, &'static str> {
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
                    if let Some(v) = self.model.embed(body) {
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
    pub(super) fn best(&self, data: &[u8], source: &str) -> Option<(std::ops::Range<usize>, f32)> {
        let mut best = None;
        let mut threshold = MIN_SCORE;
        for row in data.as_chunks::<RECORD>().0 {
            let (mut dot, mut norm) = (0., 0f32);
            for (x, y) in self.query.iter().zip(&row[8..]) {
                let n = *y as i8 as f32;
                dot += x * n;
                norm += n * n;
            }
            let score = dot / norm.sqrt();
            if score >= threshold {
                let start = u32::from_le_bytes(row[..4].try_into().unwrap()) as usize;
                let end = u32::from_le_bytes(row[4..8].try_into().unwrap()) as usize;
                if start < end && source.get(start..end).is_some() {
                    threshold = score;
                    best = Some((start..end, score.min(1.)));
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            let q = Meaning::new(dir.path(), query, None).unwrap();
            let score = |s: &str| {
                let v = q.model.embed(s).unwrap();
                let score = v.iter().zip(q.query).map(|(a, b)| a * b).sum::<f32>();
                let data = q.passages(s, &cancel).unwrap();
                let best = q.best(&data, s);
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

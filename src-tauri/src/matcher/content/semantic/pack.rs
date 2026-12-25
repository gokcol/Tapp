//! Offline Model2Vec data packs. Both share the vocabulary, dimensions and
//! cache budget. Only the on-disk representation of each token vector differs.
use super::super::local::{policy::Policy, stamp};
use crate::resources::Pressure;
use sha2::{Digest, Sha256};
#[cfg(not(unix))]
use std::io::SeekFrom;
#[cfg(unix)]
use std::os::unix::fs::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Error, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::Manager;
use unicode_normalization::UnicodeNormalization;

pub(super) const NAME: &str = "multilingual-v1.tappmodel";
pub(super) const PRECISION_NAME: &str = "multilingual-precision-v1.tappmodel";
pub(super) const D: usize = 256;
pub(super) type Vector = [f32; D];

const HEADER: usize = 4096;
const SLOTS: usize = 1 << 20;
const START: usize = HEADER + SLOTS * 16;
const COUNT: usize = 500353;
const CACHE: usize = (D + 4) * 32768; // Same byte budget as the compact v1 reader.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Compact,
    Precision,
}

impl Format {
    fn row(self) -> usize {
        match self {
            Self::Compact => D + 4,
            Self::Precision => D * 4,
        }
    }

    fn length(self) -> u64 {
        (START + COUNT * self.row()) as u64
    }

    fn digest(self) -> &'static str {
        match self {
            Self::Compact => "34d9fd5d041014f6850d1472b4e3d684f4874d25c5c4ac3d66e7901b4d22cb76",
            Self::Precision => "00967c5b5af3672c6bbcf31695ee4bfb90dfb7b81b583d090ea2f6ef33085069",
        }
    }

    fn filename(self) -> &'static str {
        match self {
            Self::Compact => NAME,
            Self::Precision => PRECISION_NAME,
        }
    }

    fn open(path: &Path) -> io::Result<(File, Self)> {
        if !path.is_absolute() || !path.symlink_metadata()?.is_file() {
            return Err(Error::other("Choose a Tapp Find multilingual model file."));
        }
        let mut file = File::open(path)?;
        let mut magic = [0; 8];
        file.read_exact(&mut magic)?;
        let len = file.metadata()?.len();
        let format = match &magic {
            b"TAPPMV01" if len == Self::Compact.length() => Self::Compact,
            b"TAPPMF01" if len == Self::Precision.length() => Self::Precision,
            _ => {
                return Err(Error::other(
                    "Choose the compact or precision multilingual v1 pack.",
                ))
            }
        };
        file.rewind()?;
        Ok((file, format))
    }

    fn installed(self, dir: &Path) -> bool {
        Self::open(&dir.join(self.filename())).is_ok_and(|(_, format)| format == self)
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Packs {
    compact: bool,
    precision: bool,
}

fn directory(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path().app_local_data_dir().map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn model_installed(app: tauri::AppHandle) -> Result<bool, String> {
    Ok(Format::Compact.installed(&directory(&app)?))
}

#[tauri::command]
pub(crate) fn model_packs(app: tauri::AppHandle) -> Result<Packs, String> {
    let dir = directory(&app)?;
    Ok(Packs {
        compact: Format::Compact.installed(&dir),
        precision: Format::Precision.installed(&dir),
    })
}

#[tauri::command]
pub(crate) async fn import_model(app: tauri::AppHandle, source: PathBuf) -> Result<String, String> {
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || install_pack(&source, &dir))
        .await
        .map_err(|e| e.to_string())?
        .map(|pack| match pack {
            Format::Compact => "compact".into(),
            Format::Precision => "precision".into(),
        })
        .map_err(|e| e.to_string())
}

// Preserve the original test helper's explicit destination API.
#[cfg(test)]
pub(crate) fn install(source: &Path, destination: &Path) -> io::Result<()> {
    let (file, format) = Format::open(source)?;
    copy_verified(file, format, destination)
}

fn install_pack(source: &Path, dir: &Path) -> io::Result<Format> {
    let (file, format) = Format::open(source)?;
    copy_verified(file, format, &dir.join(format.filename()))?;
    Ok(format)
}

fn copy_verified(source: File, format: Format, destination: &Path) -> io::Result<()> {
    let mut file = source.take(format.length() + 1);
    let dir = destination
        .parent()
        .ok_or_else(|| Error::other("Unavailable model folder."))?;
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{}-{}.tmp", format.filename(), std::process::id()));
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
        if format!("{:x}", hash.finalize()) != format.digest() {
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

pub(super) struct Model {
    format: Format,
    table: Vec<u8>,
    #[cfg(unix)]
    file: File,
    #[cfg(not(unix))]
    file: Mutex<File>,
}

const KEEP_WARM: Duration = Duration::from_secs(30);

struct WarmModel {
    path: PathBuf,
    stamp: String,
    expires: Instant,
    model: Arc<Model>,
}

// Share only the vocabulary and frequent vectors, never document or query
// text. A stale or superseded load cannot repopulate the single spare slot.
struct ModelCache {
    warm: Option<WarmModel>,
    generation: u64,
    watching: bool,
}

static CACHE_SLOT: Mutex<ModelCache> = Mutex::new(ModelCache {
    warm: None,
    generation: 0,
    watching: false,
});

fn retain_model(policy: &Policy) -> bool {
    policy.continuous && policy.workers == 4 && policy.cache_mib >= 8
}

impl ModelCache {
    fn lookup(
        &mut self,
        path: &Path,
        key: &str,
        format: Format,
        now: Instant,
    ) -> Option<Arc<Model>> {
        let warm = self.warm.as_mut()?;
        if warm.expires <= now
            || warm.path != path
            || warm.stamp != key
            || warm.model.format != format
        {
            return None;
        }
        warm.expires = now + KEEP_WARM;
        Some(warm.model.clone())
    }

    fn remember(generation: u64, warm: WarmModel) {
        let mut cache = CACHE_SLOT.lock().unwrap();
        if cache.generation != generation {
            return;
        }
        cache.warm = Some(warm);
        if cache.watching {
            return;
        }
        cache.watching = true;
        drop(cache);
        // One short-lived watcher, even if the selected pack changes often.
        if std::thread::Builder::new()
            .name("model-expiry".into())
            .spawn(Self::watch)
            .is_err()
        {
            let mut cache = CACHE_SLOT.lock().unwrap();
            cache.watching = false;
            let old = cache.warm.take();
            drop(cache);
            drop(old);
        }
    }

    fn watch() {
        let pressure = Pressure::default();
        loop {
            let high = pressure.high();
            let mut cache = CACHE_SLOT.lock().unwrap();
            if let Some(wait) = cache.wait_time(Instant::now(), high) {
                drop(cache);
                std::thread::sleep(wait);
            } else {
                cache.watching = false;
                let old = cache.warm.take();
                drop(cache);
                drop(old);
                return;
            }
        }
    }

    fn wait_time(&self, now: Instant, high: bool) -> Option<Duration> {
        let wait = self.warm.as_ref()?.expires.checked_duration_since(now)?;
        (!high && !wait.is_zero()).then_some(wait.min(Duration::from_secs(2)))
    }
}

impl Model {
    pub(super) fn load(path: &Path, policy: &Policy) -> Result<Arc<Self>, String> {
        let (mut file, format) = Format::open(path).map_err(|_| {
            "Install the selected multilingual pack under Index & OCR to search by meaning."
        })?;
        // Revalidate the open handle, including identity, length and mtime.
        // Reads and the final close of an evicted handle stay outside the lock.
        let keep = retain_model(policy) && !Pressure::default().high();
        let key = if keep {
            file.metadata().ok().and_then(|meta| stamp(&meta, ""))
        } else {
            None
        };
        let mut cache = CACHE_SLOT.lock().unwrap();
        if let Some(hit) = key
            .as_ref()
            .and_then(|key| cache.lookup(path, key, format, Instant::now()))
        {
            return Ok(hit);
        }
        cache.generation = cache.generation.wrapping_add(1);
        let generation = cache.generation;
        let old = cache.warm.take();
        drop(cache);
        drop(old);

        // Eco streams every vector through the existing positional reader.
        let bytes = if policy.cache_mib <= 2 {
            START
        } else {
            START + CACHE
        };
        let mut table = vec![0; bytes];
        file.read_exact(&mut table)
            .map_err(|_| "The local model pack is incomplete.")?;
        let model = Arc::new(Self {
            format,
            table,
            #[cfg(unix)]
            file,
            #[cfg(not(unix))]
            file: Mutex::new(file),
        });
        if let Some(stamp) = key {
            ModelCache::remember(
                generation,
                WarmModel {
                    path: path.to_owned(),
                    stamp,
                    expires: Instant::now() + KEEP_WARM,
                    model: model.clone(),
                },
            );
        }
        Ok(model)
    }

    // Rare tokens share a file across document readers. Positional reads
    // avoid moving its cursor and preserve parallelism on Unix.
    #[cfg(unix)]
    fn read_row(&self, start: usize, row: &mut [u8]) -> io::Result<()> {
        self.file.read_exact_at(row, start as u64)
    }

    #[cfg(not(unix))]
    fn read_row(&self, start: usize, row: &mut [u8]) -> io::Result<()> {
        let mut file = self.file.lock().unwrap();
        file.seek(SeekFrom::Start(start as u64))?;
        file.read_exact(row)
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
        let width = self.format.row();
        let pos = START + id * width;
        let mut raw;
        let row = if let Some(row) = self.table.get(pos..pos + width) {
            row
        } else {
            raw = [0; D * 4];
            if self.read_row(pos, &mut raw[..width]).is_err() {
                return;
            }
            &raw[..width]
        };
        match self.format {
            Format::Compact => {
                let scale = f32::from_le_bytes(row[..4].try_into().unwrap());
                for (target, x) in vector.iter_mut().zip(&row[4..]) {
                    *target += (*x as i8 as f32) * scale;
                }
            }
            Format::Precision => {
                for (target, bytes) in vector.iter_mut().zip(row.as_chunks::<4>().0) {
                    *target += f32::from_le_bytes(*bytes);
                }
            }
        }
    }
    // Highest-scoring segmentation under the packed unigram vocabulary.
    fn word(&self, text: &str, best: &mut Vec<(f32, usize, u32)>, v: &mut Vector) {
        best.clear();
        best.resize(text.len() + 1, (f32::NEG_INFINITY, 0, 0));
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
    pub(super) fn embed(&self, text: &str) -> Option<Vector> {
        let mut v = [0.; D];
        // Reuse the bounded segmentation buffers across every word in a passage.
        let mut token = String::with_capacity(32);
        let mut best = Vec::with_capacity(32);
        for word in text
            .split(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
            .filter(|s| !s.is_empty())
        {
            token.clear();
            token.push('▁');
            if word.is_ascii() {
                token.push_str(&word[..word.len().min(80)]);
            } else {
                token.extend(word.nfkc().take(80));
            }
            self.word(&token, &mut best, &mut v);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_retention_requires_explicit_performance_settings() {
        let mut policy = Policy::default();
        assert!(!retain_model(&policy));
        policy.workers = 4;
        policy.cache_mib = 8;
        assert!(!retain_model(&policy));
        policy.continuous = true;
        assert!(retain_model(&policy));
        policy.workers = 2;
        assert!(!retain_model(&policy));
        policy.workers = 4;
        policy.cache_mib = 4;
        assert!(!retain_model(&policy));
    }

    #[test]
    fn retained_model_checks_identity_and_expires_on_pressure_or_timeout() {
        let start = Instant::now();
        let path = Path::new(NAME);
        let format = Format::Compact;
        let file = tempfile::tempfile().unwrap();
        let model = Arc::new(Model {
            format,
            table: Vec::new(),
            #[cfg(unix)]
            file,
            #[cfg(not(unix))]
            file: Mutex::new(file),
        });
        let mut cache = ModelCache {
            warm: Some(WarmModel {
                path: path.to_owned(),
                stamp: "original".into(),
                expires: start + KEEP_WARM,
                model: model.clone(),
            }),
            generation: 1,
            watching: true,
        };
        assert!(cache
            .lookup(Path::new("other"), "original", format, start)
            .is_none());
        assert!(cache.lookup(path, "changed", format, start).is_none());
        assert!(cache
            .lookup(path, "original", Format::Precision, start)
            .is_none());
        let next = start + Duration::from_secs(15);
        assert!(Arc::ptr_eq(
            &model,
            &cache.lookup(path, "original", format, next).unwrap()
        ));
        assert_eq!(cache.wait_time(next, true), None);
        assert_eq!(
            cache.wait_time(start + KEEP_WARM, false),
            Some(Duration::from_secs(2))
        );
        assert_eq!(cache.wait_time(next + KEEP_WARM, false), None);
        assert!(cache
            .lookup(path, "original", format, next + KEEP_WARM)
            .is_none());
    }

    #[test]
    fn wrong_format_or_length_is_never_installed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("untrusted.tappmodel");
        fs::write(&source, b"TAPPMF01").unwrap();
        assert!(install_pack(&source, dir.path()).is_err());
        let out = OpenOptions::new().write(true).open(&source).unwrap();
        out.set_len(Format::Compact.length()).unwrap();
        drop(out);
        assert!(install_pack(&source, dir.path()).is_err());
        assert!(!Format::Compact.installed(dir.path()));
        assert!(!Format::Precision.installed(dir.path()));
    }

    #[test]
    fn failed_verification_preserves_an_existing_model() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let destination = dir.path().join(PRECISION_NAME);
        fs::write(&source, b"tampered input").unwrap();
        fs::write(&destination, b"original").unwrap();
        assert!(
            copy_verified(File::open(source).unwrap(), Format::Precision, &destination).is_err()
        );
        assert_eq!(fs::read(destination).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    #[ignore = "requires both packs and an isolated cache (--test-threads=1)"]
    fn performance_reuses_only_one_pack_and_balanced_releases_it() {
        let performance = Policy {
            cache_mib: 8,
            workers: 4,
            continuous: true,
            ..Policy::default()
        };
        let mut previous = std::sync::Weak::new();
        for key in ["TAPP_MODEL", "TAPP_PRECISION_MODEL"] {
            let path = PathBuf::from(std::env::var_os(key).unwrap());
            let start = Instant::now();
            let model = Model::load(&path, &performance).unwrap();
            let initial = start.elapsed();
            assert!(previous.upgrade().is_none());
            previous = Arc::downgrade(&model);
            drop(model);
            let start = Instant::now();
            let again = Model::load(&path, &performance).unwrap();
            eprintln!("{key} initial {initial:?}, repeat {:?}", start.elapsed());
            if !Pressure::default().high() {
                assert!(Arc::ptr_eq(&again, &previous.upgrade().unwrap()));
            }
        }
        let path = PathBuf::from(std::env::var_os("TAPP_PRECISION_MODEL").unwrap());
        let _balanced = Model::load(&path, &Policy::default()).unwrap();
        assert!(previous.upgrade().is_none());
    }

    #[test]
    #[ignore = "requires TAPP_PRECISION_MODEL and TAPP_MODEL"]
    fn precision_and_compact_coexist() {
        use super::super::Meaning;
        use std::sync::atomic::AtomicBool;

        let dir = tempfile::tempdir().unwrap();
        let topic = "information security audit";
        let query = |choice| {
            Meaning::topic(
                Some(dir.path()),
                topic,
                None,
                false,
                choice,
                &Policy::default(),
            )
        };
        let mut vectors = Vec::new();
        for (key, format) in [
            ("TAPP_PRECISION_MODEL", Format::Precision),
            ("TAPP_MODEL", Format::Compact),
        ] {
            let src = PathBuf::from(std::env::var_os(key).unwrap());
            assert_eq!(install_pack(&src, dir.path()).unwrap(), format);
            assert!(format.installed(dir.path()));
            let path = dir.path().join(format.filename());
            let m = Model::load(&path, &Policy::default()).unwrap();
            assert_eq!(m.format, format);
            assert_eq!(m.table.len(), START + CACHE);
            assert_eq!(Arc::strong_count(&m), 1);
            let embedding = m.embed("Güvenlik denetimi — Reisebericht").unwrap();
            assert!(embedding.iter().all(|v| v.is_finite()));
            let eco = Model::load(
                &path,
                &Policy {
                    cache_mib: 2,
                    ..Policy::default()
                },
            )
            .unwrap();
            assert_eq!(eco.table.len(), START);
            assert_eq!(Arc::strong_count(&eco), 1);
            assert_eq!(
                eco.embed("Güvenlik denetimi — Reisebericht").unwrap(),
                embedding
            );
            drop(eco);
            vectors.push(embedding);
            let mut tail = [0.; D];
            m.add((COUNT - 1) as u32, &mut tail);
            assert!(tail.iter().any(|&v| v != 0.));
            if format == Format::Precision {
                // Cross-check both the cached and streamed rows against the
                // first and last F32 values in the pinned source weights.
                let mut cached = [0.; D];
                m.add(2, &mut cached);
                assert_eq!(cached[0].to_bits(), 0x3f110b15);
                assert_eq!(cached[D - 1].to_bits(), 0xbdb78c92);
                assert_eq!(tail[0].to_bits(), 0x3f02fc14);
                assert_eq!(tail[D - 1].to_bits(), 0xbe4bcc64);
                drop(m);
                assert!(query("auto").unwrap().precision);
                assert!(query("compact").is_err());
            }
        }
        assert!(Format::Compact.installed(dir.path()));
        assert!(Format::Precision.installed(dir.path()));
        assert_ne!(vectors[0], vectors[1]);
        let score = vectors[0]
            .iter()
            .zip(&vectors[1])
            .map(|(a, b)| a * b)
            .sum::<f32>();
        assert!(score > 0.99);

        // Existing compact index rows must be usable by the precision reranker.
        let cancel = AtomicBool::new(false);
        let text = format!("Pruning fruit trees in winter\n{topic}\nTravel expenses");
        let compact = query("auto").unwrap();
        assert!(!compact.precision);
        let cached = compact.passages(&text, &cancel).unwrap();
        drop(compact);
        let full = query("precision").unwrap();
        assert!(full.precision);
        let hit = full.rank(&cached, &text, &cancel).unwrap();
        assert_eq!(&text[hit.range], topic);
        assert!((hit.score - 1.).abs() < 0.00001);
    }
}

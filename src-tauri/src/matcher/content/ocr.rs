//! Only run installed, local OCR tools on explicitly opted-in searches.
//! Pass bytes on stdin so the tool cannot reopen an unchecked path.
use super::Document;
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(super) fn image(ext: &str) -> bool {
    ["png", "jpg", "jpeg", "bmp", "webp"]
        .iter()
        .any(|e| ext.eq_ignore_ascii_case(e))
}

pub(crate) fn valid(code: &str) -> bool {
    (2..=32).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn installed(tool: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let dirs = {
        let base = PathBuf::from(std::env::var_os("ProgramFiles")?);
        [
            base.join("Tesseract-OCR"),
            base.join("poppler/Library/bin"),
            base.join("poppler/bin"),
        ]
    };
    #[cfg(not(windows))]
    let dirs = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
    dirs.iter()
        .map(|dir| dir.join(format!("{}{}", tool, std::env::consts::EXE_SUFFIX)))
        .find(|p| p.is_file())
}

fn run(
    tool: &str,
    args: &[&str],
    input: &[u8],
    cap: usize,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, &'static str> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled");
    }
    let mut cmd = Command::new(installed(tool).ok_or("missing OCR")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(args)
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "missing OCR")?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    std::thread::scope(|s| {
        let writer = s.spawn(move || stdin.write_all(input));
        let reader = s.spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .take(cap as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        });
        let start = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(25) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if cancel.load(Ordering::Relaxed) {
                    "cancelled"
                } else {
                    "OCR failed"
                });
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(15)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("OCR failed");
                }
            }
        }
        writer.join().unwrap().map_err(|_| "OCR failed")?;
        let bytes = reader.join().unwrap().map_err(|_| "OCR failed")?;
        if bytes.len() > cap {
            return Err("too large");
        }
        Ok(bytes)
    })
}

#[derive(serde::Serialize)]
pub(crate) struct Tools {
    languages: Vec<String>,
    pdf: bool,
}

pub(crate) fn tools() -> Tools {
    let list = run(
        "tesseract",
        &["--list-langs"],
        &[],
        65536,
        &AtomicBool::new(false),
    )
    .unwrap_or_default();
    let languages = String::from_utf8_lossy(&list)
        .lines()
        .skip(1)
        .filter(|s| valid(s) && !matches!(*s, "osd" | "snum"))
        .map(str::to_owned)
        .collect();
    Tools {
        languages,
        pdf: installed("pdftoppm").is_some(),
    }
}

fn recognize(bytes: &[u8], language: &str, cancel: &AtomicBool) -> Result<String, &'static str> {
    if !valid(language) {
        return Err("missing OCR");
    }
    if !matches!(
        imagesize::image_type(bytes),
        Ok(imagesize::ImageType::Png
            | imagesize::ImageType::Jpeg
            | imagesize::ImageType::Bmp
            | imagesize::ImageType::Webp)
    ) {
        return Err("unreadable");
    }
    let size = imagesize::blob_size(bytes).map_err(|_| "unreadable")?;
    if size.width.saturating_mul(size.height) > 24_000_000 {
        return Err("too large");
    }
    let result = run(
        "tesseract",
        &["stdin", "stdout", "-l", language],
        bytes,
        1024 * 1024,
        cancel,
    )?;
    String::from_utf8(result).map_err(|_| "OCR failed")
}

pub(super) fn picture(
    bytes: &[u8],
    language: &str,
    cancel: &AtomicBool,
) -> Result<Document, &'static str> {
    let mut doc = Document::empty();
    doc.text = recognize(bytes, language, cancel)?;
    doc.locations.image = true;
    doc.finish()
}

pub(super) fn page(
    data: &[u8],
    number: usize,
    language: &str,
    cancel: &AtomicBool,
) -> Result<String, &'static str> {
    let page = number.to_string();
    let bytes = run(
        "pdftoppm",
        &[
            "-f",
            &page,
            "-l",
            &page,
            "-singlefile",
            "-scale-to",
            "2100",
            "-png",
            "-",
        ],
        data,
        16 * 1024 * 1024,
        cancel,
    )?;
    recognize(&bytes, language, cancel)
}

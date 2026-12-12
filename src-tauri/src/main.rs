#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod locations;
mod matcher;
mod search;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{Emitter, Manager};
use tauri_plugin_opener::OpenerExt;
#[derive(Default)]
struct Jobs(Mutex<Option<Arc<AtomicBool>>>);
#[tauri::command]
fn home() -> String {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default()
}
// Accept existing absolute filesystem paths only. Do not accept URLs, commands,
// or application arguments from the webview.
fn validate_open_path(path: &str) -> Result<(), String> {
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err("Choose an absolute file or folder path".into());
    }
    let metadata = std::fs::metadata(path).map_err(|e| format!("Cannot open item: {e}"))?;
    if !metadata.is_file() && !metadata.is_dir() {
        return Err("Only files and folders can be opened".into());
    }
    Ok(())
}
#[tauri::command]
fn open_item(app: tauri::AppHandle, path: String) -> Result<(), String> {
    validate_open_path(&path)?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}
#[tauri::command]
fn cancel(jobs: tauri::State<Jobs>) {
    if let Some(c) = jobs.0.lock().unwrap().as_ref() {
        c.store(true, Ordering::Relaxed);
    }
}
#[tauri::command]
fn search(
    app: tauri::AppHandle,
    jobs: tauri::State<Jobs>,
    query: search::Query,
    id: String,
) -> Result<(), String> {
    let matcher = search::validate(&query)?;
    let flag = Arc::new(AtomicBool::new(false));
    if let Some(old) = jobs.0.lock().unwrap().replace(flag.clone()) {
        old.store(true, Ordering::Relaxed);
    }
    std::thread::spawn(move || {
        search::run(query, matcher, flag, |event| {
            let _ = app.emit("search-update", serde_json::json!({"id":id,"event":event}));
        });
    });
    Ok(())
}
#[tauri::command]
fn export_csv(path: String, rows: Vec<search::FileEntry>) -> Result<(), String> {
    let quote = |s: &str| {
        format!(
            "\"{}\"",
            if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                format!("'{}", s.replace('"', "\"\""))
            } else {
                s.replace('"', "\"\"")
            }
        )
    };
    let mut out = String::from("Name,Path,Size bytes,Modified epoch ms,Created epoch ms\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{}\n",
            quote(&r.name),
            quote(&r.path),
            r.size,
            r.modified,
            r.created.unwrap_or(0)
        ));
    }
    std::fs::write(path, out).map_err(|e| e.to_string())
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Jobs::default())
        .invoke_handler(tauri::generate_handler![
            home,
            locations::search_locations,
            search,
            cancel,
            export_csv,
            open_item
        ])
        .on_window_event(|w, e| {
            if matches!(e, tauri::WindowEvent::Destroyed) {
                if let Some(c) = w.state::<Jobs>().0.lock().unwrap().as_ref() {
                    c.store(true, Ordering::Relaxed);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Unable to start Tapp Find");
}

#[cfg(test)]
mod tests {
    use super::validate_open_path;
    #[test]
    fn opening_requires_an_existing_absolute_file_or_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes with spaces.txt");
        std::fs::write(&file, "fixture").unwrap();
        assert!(validate_open_path(file.to_str().unwrap()).is_ok());
        assert!(validate_open_path(dir.path().to_str().unwrap()).is_ok());
        assert!(validate_open_path(dir.path().join("missing").to_str().unwrap()).is_err());
        assert!(validate_open_path("relative.txt").is_err());
        assert!(validate_open_path("https://example.com").is_err());
    }
}

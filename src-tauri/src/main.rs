#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(target_os = "macos")]
mod app_menu;
mod document;
mod locations;
mod matcher;
mod resources;
mod search;
mod updates;
use matcher::content::{discovery, maintenance};
use std::io::{self, BufWriter, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{
    ipc::{Channel, IpcResponse},
    Emitter, Manager,
};
use tauri_plugin_opener::OpenerExt;
#[derive(Default)]
struct Jobs {
    current: Mutex<Option<(String, Arc<AtomicBool>)>>,
    gate: Arc<Mutex<()>>,
    preview: Mutex<Option<Arc<AtomicBool>>>,
}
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
fn cancel(jobs: tauri::State<Jobs>, id: Option<String>) {
    if let Some((job, c)) = jobs.current.lock().unwrap().as_ref() {
        if id.as_ref().is_none_or(|i| i == job) {
            c.store(true, Ordering::Relaxed);
        }
    }
}
#[tauri::command]
async fn document_tools() -> Result<matcher::content::ocr::Tools, String> {
    tauri::async_runtime::spawn_blocking(matcher::content::ocr::tools)
        .await
        .map_err(|e| e.to_string())
}

fn prepare_index(app: &tauri::AppHandle, query: &mut search::Query) {
    if query.local_index
        || query.related.is_some()
        || query
            .rules
            .iter()
            .any(|r| matches!(r.op.as_str(), "semantic" | "smart"))
    {
        query.index_file = maintenance::database(app).ok();
    }
}

#[tauri::command]
async fn match_page(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    mut query: search::Query,
    file: search::FileEntry,
    offset: usize,
) -> Result<Box<matcher::content::Matches>, String> {
    prepare_index(&app, &mut query);
    let flag = Arc::new(AtomicBool::new(false));
    if let Some(old) = jobs.preview.lock().unwrap().replace(flag.clone()) {
        old.store(true, Ordering::Relaxed);
    }
    let gate = jobs.gate.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _foreground = resources::Foreground::begin();
        let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
        if flag.load(Ordering::Relaxed) {
            return Err("Search cancelled.".into());
        }
        search::match_page(query, &file, offset, &flag)
    })
    .await
    .map_err(|e| e.to_string())?
}

impl Jobs {
    fn begin(&self, id: String) -> Arc<AtomicBool> {
        if let Some(preview) = self.preview.lock().unwrap().take() {
            preview.store(true, Ordering::Relaxed);
        }
        let flag = Arc::new(AtomicBool::new(false));
        if let Some((_, old)) = self.current.lock().unwrap().replace((id, flag.clone())) {
            old.store(true, Ordering::Relaxed);
        }
        flag
    }
}

#[tauri::command]
async fn discover(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    mut query: search::Query,
    files: Vec<discovery::Target>,
    operation: discovery::Operation,
    question: String,
    id: String,
) -> Result<discovery::Report, String> {
    prepare_index(&app, &mut query);
    let flag = jobs.begin(id.clone());
    let gate = jobs.gate.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _foreground = resources::Foreground::begin();
        let _guard = gate.lock().unwrap_or_else(|poison| poison.into_inner());
        let mut last = std::time::Instant::now();
        discovery::run(query, files, operation, &question, &flag, |done, total| {
            if last.elapsed().as_millis() >= 100 {
                let _ = app.emit("discovery-progress", (&id, done, total));
                last = std::time::Instant::now();
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn search(
    app: tauri::AppHandle,
    jobs: tauri::State<'_, Jobs>,
    query: search::Query,
    id: String,
    results: Channel,
) -> Result<(), String> {
    let mut query = query;
    prepare_index(&app, &mut query);
    let flag = jobs.begin(id.clone());
    // Acquire before loading a model or allocating reader pools. A superseded
    // preview waiting here never allocates its own resources.
    let gate = jobs.gate.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _foreground = resources::Foreground::begin();
        let _guard = gate.lock().unwrap_or_else(|poison| poison.into_inner());
        if flag.load(Ordering::Relaxed) {
            return Err("Search cancelled.".to_owned());
        }
        let matcher = search::prepare(&query, &flag)?;
        // Channel sends large batches as data instead of evaluating a new
        // JavaScript program for each batch. Fail the job if delivery stops.
        let mut delivery = Ok(());
        search::run(query, matcher, flag.clone(), |event| {
            if delivery.is_ok() {
                delivery = event.body().and_then(|body| results.send(body));
                if delivery.is_err() {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        });
        delivery.map_err(|err| err.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn csv_text(out: &mut impl Write, value: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        out.write_all(b"'")?;
    }
    for part in value.split_inclusive('"') {
        out.write_all(part.as_bytes())?;
        if part.ends_with('"') {
            out.write_all(b"\"")?;
        }
    }
    out.write_all(b"\"")
}

fn write_csv(mut out: impl Write, rows: Vec<search::FileEntry>) -> io::Result<()> {
    out.write_all(b"Name,Path,Size bytes,Modified epoch ms,Created epoch ms\n")?;
    for r in rows {
        csv_text(&mut out, &r.name)?;
        out.write_all(b",")?;
        csv_text(&mut out, &r.path)?;
        writeln!(out, ",{},{},{}", r.size, r.modified, r.created.unwrap_or(0))?;
    }
    out.flush()
}

#[tauri::command]
async fn export_csv(path: String, rows: Vec<search::FileEntry>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::fs::File::create(path)?;
        write_csv(BufWriter::with_capacity(64 * 1024, file), rows)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
fn main() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_menu::menu).on_menu_event(|app, event| {
        let action = event.id().as_ref();
        if matches!(
            action,
            "about" | "help" | "whats-new" | "check-updates" | "settings"
        ) {
            if let Some(window) = app.get_webview_window("main") {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.unminimize();
                }
                let _ = window.emit("app-updates", action);
            }
        }
    });
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Jobs::default())
        .manage(maintenance::Service::default())
        .invoke_handler(tauri::generate_handler![
            home,
            updates::update_info,
            updates::check_for_updates,
            updates::open_update_page,
            updates::open_app_link,
            locations::search_locations,
            search,
            discover,
            cancel,
            export_csv,
            document_tools,
            match_page,
            maintenance::clear_document_index,
            maintenance::compact_document_index,
            matcher::content::semantic::pack::import_model,
            matcher::content::semantic::pack::model_packs,
            matcher::content::semantic::pack::model_installed,
            maintenance::index_status,
            resources::process_memory,
            maintenance::index_activity,
            maintenance::pause_indexing,
            maintenance::manage_index,
            open_item
        ])
        .on_window_event(|w, e| {
            if matches!(e, tauri::WindowEvent::Destroyed) {
                w.state::<maintenance::Service>().cancel();
                if let Some((_, c)) = w.state::<Jobs>().current.lock().unwrap().as_ref() {
                    c.store(true, Ordering::Relaxed);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Unable to start Tapp Find");
}

#[cfg(test)]
mod tests {
    use super::{search::FileEntry, validate_open_path, write_csv};

    #[test]
    fn streaming_csv_preserves_escaping_unicode_and_missing_dates() {
        let rows = vec![FileEntry {
            matches: None,
            name: "=a,\"é\"\n.txt".into(),
            path: "/text/\"\"".into(),
            size: 42,
            modified: 123,
            created: None,
            accessed: None,
            kind: "file".into(),
            extension: "txt".into(),
        }];
        let mut out = Vec::new();
        write_csv(&mut out, rows).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                "Name,Path,Size bytes,Modified epoch ms,Created epoch ms\n",
                "\"'=a,\"\"é\"\"\n.txt\",\"/text/\"\"\"\"\",42,123,0\n"
            )
        );
    }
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

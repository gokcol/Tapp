//! Read-only update discovery. Identify the installation locally before any
//! network request, including when opening a release outside the app.
mod github;
#[cfg(windows)]
mod store;

use serde::Serialize;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri_plugin_opener::OpenerExt;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    Github,
    #[cfg(windows)]
    Store,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Info {
    installed: &'static str,
    channel: Channel,
}

#[derive(Serialize)]
pub(crate) struct Report {
    #[serde(flatten)]
    info: Info,
    available: bool,
    // Microsoft Store reports availability without a pending version.
    version: Option<String>,
}

#[tauri::command]
pub(crate) fn update_info() -> Result<Info, String> {
    #[cfg(windows)]
    let channel = if store::is_packaged()? {
        Channel::Store
    } else {
        Channel::Github
    };
    #[cfg(not(windows))]
    let channel = Channel::Github;
    Ok(Info {
        installed: env!("CARGO_PKG_VERSION"),
        channel,
    })
}

#[cfg(windows)]
fn hwnd(window: &tauri::WebviewWindow) -> Result<isize, String> {
    window
        .hwnd()
        .map(|handle| handle.0 as isize)
        .map_err(|_| "The Tapp Find window is unavailable.".into())
}

#[cfg(windows)]
async fn check_store(window: tauri::WebviewWindow) -> Result<bool, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = window.clone();
    window
        .run_on_main_thread(move || {
            if !tx.is_closed() {
                let _ = tx.send(hwnd(&handle).and_then(store::prepare));
            }
        })
        .map_err(|_| "Could not start the Microsoft Store check.")?;
    rx.await
        .map_err(|_| "Microsoft Store check interrupted.")??
        .await
}

static CHECKING: AtomicBool = AtomicBool::new(false);
struct Check;
impl Drop for Check {
    fn drop(&mut self) {
        CHECKING.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub(crate) async fn check_for_updates(window: tauri::WebviewWindow) -> Result<Report, String> {
    #[cfg(not(windows))]
    let _ = window;
    if CHECKING.swap(true, Ordering::Acquire) {
        return Err("An update check is already running.".into());
    }
    let _guard = Check;
    let info = update_info()?;
    tokio::time::timeout(Duration::from_secs(30), async {
        match info.channel {
            Channel::Github => {
                let version = github::check(info.installed).await?;
                Ok(Report {
                    info,
                    available: version.is_some(),
                    version,
                })
            }
            #[cfg(windows)]
            Channel::Store => Ok(Report {
                info,
                available: check_store(window).await?,
                version: None,
            }),
        }
    })
    .await
    .map_err(|_| "The update check timed out. Please try again.")?
}

// No URLs, commands or installer paths from the webview or the API.
#[tauri::command]
pub(crate) fn open_update_page(
    window: tauri::WebviewWindow,
    version: Option<String>,
) -> Result<(), String> {
    match update_info()?.channel {
        Channel::Github => window
            .opener()
            .open_url(github::page(version.as_deref())?, None::<&str>)
            .map_err(|_| "Could not open GitHub. Try again in your default browser.".into()),
        #[cfg(windows)]
        Channel::Store => store::open(hwnd(&window)?),
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    // Keep About, Services, Quit, standard shortcuts and window commands.
    if let Some(items) = menu.items()?.first().and_then(|item| item.as_submenu()) {
        items.insert_items(
            &[
                &MenuItem::with_id(
                    app,
                    "check-updates",
                    "Check for Updates…",
                    true,
                    None::<&str>,
                )?,
                &MenuItem::with_id(app, "whats-new", "What’s New", true, None::<&str>)?,
            ],
            1,
        )?;
    }
    Ok(menu)
}

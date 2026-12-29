//! Read-only update discovery. Identify the installation locally before any
//! network request, including when opening a release outside the app.
mod distribution;
#[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
mod github;
#[cfg(windows)]
mod store;

use distribution::REPOSITORY;
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri_plugin_opener::OpenerExt;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    #[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
    Github,
    #[cfg(windows)]
    Store,
    #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
    Apple,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Info {
    installed: &'static str,
    platform: &'static str,
    channel: Channel,
    listing: bool,
}

#[derive(Serialize)]
pub(crate) struct Report {
    #[serde(flatten)]
    info: Info,
    available: bool,
    // Microsoft Store reports availability without a pending version.
    version: Option<String>,
}

#[cfg(target_os = "macos")]
pub(crate) const fn mac_app_store() -> bool {
    cfg!(feature = "mac-app-store")
}

#[cfg(target_os = "macos")]
pub(crate) fn apple_listing_available() -> bool {
    distribution::apple_listing(distribution::APPLE_ID).is_some()
}

#[tauri::command]
pub(crate) fn update_info() -> Result<Info, String> {
    #[cfg(windows)]
    let channel = if store::is_packaged()? {
        Channel::Store
    } else {
        Channel::Github
    };
    #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
    let channel = Channel::Apple;
    #[cfg(not(any(windows, all(target_os = "macos", feature = "mac-app-store"))))]
    let channel = Channel::Github;
    Ok(Info {
        installed: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        channel,
        #[cfg(target_os = "macos")]
        listing: !mac_app_store() || apple_listing_available(),
        #[cfg(not(target_os = "macos"))]
        listing: true,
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
async fn check_store(window: tauri::WebviewWindow, guard: Check) -> Result<bool, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = window.clone();
    window
        .run_on_main_thread(move || {
            if !tx.is_closed() {
                let _ = tx.send(hwnd(&handle).and_then(|owner| store::prepare(owner, guard)));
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
            #[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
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
                available: check_store(window, _guard).await?,
                version: None,
            }),
            #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
            Channel::Apple => Err("Updates are managed by the Mac App Store.".into()),
        }
    })
    .await
    .map_err(|_| "The update check timed out. Please try again.")?
}

fn open_url(window: &tauri::WebviewWindow, url: String) -> Result<(), String> {
    window
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|_| "Could not open the link. Check your default browser and try again.".into())
}

// No URLs, commands or installer paths from the webview or the API.
#[tauri::command]
pub(crate) fn open_update_page(
    window: tauri::WebviewWindow,
    version: Option<String>,
) -> Result<(), String> {
    match update_info()?.channel {
        #[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
        Channel::Github => open_url(&window, github::page(version.as_deref())?),
        #[cfg(windows)]
        Channel::Store => store::open(hwnd(&window)?, false),
        #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
        Channel::Apple => {
            let _ = version;
            distribution::open_apple(distribution::APPLE_ID, false, |url| open_url(&window, url))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AppLink {
    Feedback,
    Support,
    Privacy,
}

#[tauri::command]
pub(crate) fn open_app_link(window: tauri::WebviewWindow, target: AppLink) -> Result<(), String> {
    match target {
        AppLink::Support => open_url(&window, format!("{REPOSITORY}/issues")),
        AppLink::Privacy => open_url(&window, format!("{REPOSITORY}/blob/main/PRIVACY.md")),
        AppLink::Feedback => match update_info()?.channel {
            #[cfg(not(all(target_os = "macos", feature = "mac-app-store")))]
            Channel::Github => open_url(&window, REPOSITORY.into()),
            #[cfg(windows)]
            Channel::Store => store::open(hwnd(&window)?, true),
            #[cfg(all(target_os = "macos", feature = "mac-app-store"))]
            Channel::Apple => {
                distribution::open_apple(distribution::APPLE_ID, true, |url| open_url(&window, url))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_matches_the_build_without_inventing_a_build_number() {
        let info = serde_json::to_value(update_info().unwrap()).unwrap();
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(info["installed"], config["version"]);
        assert_eq!(info["platform"], std::env::consts::OS);
        assert!(info.get("build").is_none());
        let apple = cfg!(all(target_os = "macos", feature = "mac-app-store"));
        assert_eq!(info["channel"], if apple { "apple" } else { "github" });
        assert_eq!(info["listing"], !apple);
    }

    #[test]
    fn only_named_links_are_accepted() {
        assert_eq!(REPOSITORY, "https://github.com/gokcol/Tapp");
        for name in ["feedback", "support", "privacy"] {
            assert!(serde_json::from_value::<AppLink>(name.into()).is_ok());
        }
        assert!(serde_json::from_value::<AppLink>("https://example.com".into()).is_err());
    }
}

//! Extend the platform menu without replacing Edit, Services, Hide or Quit.
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, HELP_SUBMENU_ID};
use tauri::{AppHandle, Wry};

const ABOUT: &str = "About Tapp Find";
const NOTES: &str = "What’s New";
const SETTINGS: &str = "Settings…";

// An unpublished Apple edition has neither an external listing nor a checker.
fn update_title(apple: bool, listing: bool) -> Option<&'static str> {
    match (apple, listing) {
        (true, true) => Some("Open Mac App Store"),
        (true, false) => None,
        _ => Some("Check for Updates…"),
    }
}

pub(crate) fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    let items = menu.items()?;
    if let Some(application) = items.first().and_then(|i| i.as_submenu()) {
        // Replace the system About panel. Keep its separator before Services.
        application.remove_at(0)?;
        application.insert_items(
            &[
                &MenuItem::with_id(app, "about", ABOUT, true, None::<&str>)?,
                &MenuItem::with_id(app, "whats-new", NOTES, true, None::<&str>)?,
                &PredefinedMenuItem::separator(app)?,
                &MenuItem::with_id(app, "settings", SETTINGS, true, Some("Cmd+Comma"))?,
            ],
            0,
        )?;
        if let Some(label) = update_title(
            crate::updates::mac_app_store(),
            crate::updates::apple_listing_available(),
        ) {
            application.insert(
                &MenuItem::with_id(app, "check-updates", label, true, None::<&str>)?,
                2,
            )?;
        }
    }
    if let Some(help) = items
        .iter()
        .find(|i| i.id().as_ref() == HELP_SUBMENU_ID)
        .and_then(|i| i.as_submenu())
    {
        // Tauri uses doubled ampersands for a literal ampersand.
        help.append(&MenuItem::with_id(
            app,
            "help",
            "Help && tutorials",
            true,
            None::<&str>,
        )?)?;
    }
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_update_menu_respects_the_distribution() {
        assert_eq!(update_title(false, false), Some("Check for Updates…"));
        assert_eq!(update_title(true, true), Some("Open Mac App Store"));
        assert_eq!(update_title(true, false), None);
    }
}

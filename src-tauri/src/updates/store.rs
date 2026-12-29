//! Packaged installations stay on the Store channel, even if a check fails.
use std::{future::Future, pin::Pin};
use windows::{
    core::{w, Interface, PCWSTR},
    ApplicationModel::{Package, PackageSignatureKind},
    Services::Store::StoreContext,
    Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, HWND},
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        UI::{
            Shell::{IInitializeWithWindow, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

const STORE_URI: PCWSTR = w!("ms-windows-store://pdp/?ProductId=9P6GJDKZ9FDM");
type Pending = Pin<Box<dyn Future<Output = Result<bool, String>> + Send>>;

pub(super) fn is_packaged() -> Result<bool, String> {
    let mut len = 0;
    // SAFETY: A null output buffer requests only the package name length.
    match unsafe { GetCurrentPackageFullName(&mut len, None) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_INSUFFICIENT_BUFFER => Ok(true),
        _ => Err("Windows could not identify this installation. Try again later.".into()),
    }
}

fn unavailable(_: windows::core::Error) -> String {
    "Could not check for updates. Open Microsoft Store or try again later.".into()
}

/// Start on the window thread. WinRT delivers the result in its own apartment,
/// so the async runtime only needs to receive a boolean or an error.
pub(super) fn prepare(hwnd: isize) -> Result<Pending, String> {
    if hwnd == 0 {
        return Err("Open the Tapp Find window to check for Store updates.".into());
    }
    let package = Package::Current().map_err(unavailable)?;
    if package.SignatureKind().map_err(unavailable)? != PackageSignatureKind::Store
        || package.IsDevelopmentMode().map_err(unavailable)?
    {
        return Err("This is a sideloaded Windows package. Install Tapp Find from Microsoft Store to receive Store updates.".into());
    }
    let family = package
        .Id()
        .and_then(|id| id.FamilyName())
        .map_err(unavailable)?;
    let context = StoreContext::GetDefault().map_err(unavailable)?;
    let owner = context
        .cast::<IInitializeWithWindow>()
        .map_err(unavailable)?;
    // SAFETY: Tauri supplies its live window handle on the UI thread.
    unsafe { owner.Initialize(HWND(hwnd as *mut _)) }.map_err(unavailable)?;
    let operation = context
        .GetAppAndOptionalStorePackageUpdatesAsync()
        .map_err(unavailable)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    operation
        .when(move |result| {
            let _context = context;
            let available = result.and_then(|updates| {
                // The iterator silently stops on a failed read. Propagate that
                // failure instead of treating an incomplete result as current.
                for i in 0..updates.Size()? {
                    if updates.GetAt(i)?.Package()?.Id()?.FamilyName()? == family {
                        return Ok(true);
                    }
                }
                Ok(false)
            });
            let _ = tx.send(available.map_err(unavailable));
        })
        .map_err(unavailable)?;
    Ok(Box::pin(async move {
        rx.await
            .map_err(|_| "Microsoft Store did not return a result.")?
    }))
}

pub(super) fn open(hwnd: isize) -> Result<(), String> {
    // SAFETY: The action and destination are fixed, null-terminated literals.
    let status = unsafe {
        ShellExecuteW(
            Some(HWND(hwnd as *mut _)),
            w!("open"),
            STORE_URI,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if status.0 as isize <= 32 {
        return Err("Could not open Microsoft Store. Find Tapp Find in your Store library.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_link_matches_package_metadata() {
        let product: serde_json::Value =
            serde_json::from_str(include_str!("../../../packaging/windows/msix/product.json"))
                .unwrap();
        // SAFETY: STORE_URI points at a static, null-terminated UTF-16 literal.
        let uri = unsafe { STORE_URI.to_string() }.unwrap();
        assert_eq!(
            uri,
            format!(
                "ms-windows-store://pdp/?ProductId={}",
                product["storeId"].as_str().unwrap()
            )
        );
    }

    #[test]
    fn unpackaged_test_binary_uses_standalone_channel() {
        assert!(!is_packaged().unwrap());
        assert!(prepare(0).is_err());
    }
}

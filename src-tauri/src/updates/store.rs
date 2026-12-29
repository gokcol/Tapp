//! Packaged installations stay on the Store channel, even if a check fails.
use super::{distribution::microsoft, Check};
use std::{future::Future, pin::Pin};
use windows::{
    core::{w, Interface, HSTRING, PCWSTR},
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

// A timeout drops the waiting future. Ask WinRT to stop the operation even
// if the window closed before the receiver started waiting.
struct CancelOnDrop<F: FnOnce()>(Option<F>);
impl<F: FnOnce()> Drop for CancelOnDrop<F> {
    fn drop(&mut self) {
        if let Some(cancel) = self.0.take() {
            cancel();
        }
    }
}

/// Start on the window thread. WinRT delivers the result in its own apartment,
/// so the async runtime only needs to receive a boolean or an error.
pub(super) fn prepare(hwnd: isize, guard: Check) -> Result<Pending, String> {
    if hwnd == 0 {
        return Err("Open the Tapp Find window to check for Store updates.".into());
    }
    let package = Package::Current().map_err(unavailable)?;
    let id = package.Id().map_err(unavailable)?;
    if !microsoft()?.eligible(
        &id.Name().map_err(unavailable)?.to_string_lossy(),
        &id.Publisher().map_err(unavailable)?.to_string_lossy(),
        package.SignatureKind().map_err(unavailable)? == PackageSignatureKind::Store,
        package.IsDevelopmentMode().map_err(unavailable)?,
    ) {
        return Err("This is a sideloaded Windows package. Install Tapp Find from Microsoft Store to receive Store updates.".into());
    }
    let family = id.FamilyName().map_err(unavailable)?;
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
            // A timed-out request must finish or acknowledge cancellation
            // before the next automatic or manual Store check can start.
            let _guard = guard;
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
    let cancel = CancelOnDrop(Some(move || {
        let _ = operation.Cancel();
    }));
    Ok(Box::pin(async move {
        let mut cancel = cancel;
        let result = rx
            .await
            .map_err(|_| "Microsoft Store did not return a result.")?;
        cancel.0 = None;
        result
    }))
}

pub(super) fn open(hwnd: isize, review: bool) -> Result<(), String> {
    microsoft()?.open(review, |url| {
        // SAFETY: The URI comes only from our compiled Store metadata. HSTRING
        // owns its UTF-16 buffer for the duration of the ShellExecuteW call.
        let status = unsafe {
            ShellExecuteW(
                Some(HWND(hwnd as *mut _)),
                w!("open"),
                &HSTRING::from(url),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        status.0 as isize > 32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpackaged_test_binary_uses_standalone_channel() {
        assert!(!is_packaged().unwrap());
        assert!(prepare(0, Check).is_err());
    }
}

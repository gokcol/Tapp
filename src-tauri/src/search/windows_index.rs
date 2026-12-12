//! In-process Windows Search. Each worker owns its WinRT apartment. No
//! interpreter, user-supplied command line or machine-wide SELECT is needed.
use super::priority;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::{RuntimeType, HSTRING},
    Storage::{
        Search::{FolderDepth, IndexedState, IndexerOption, QueryOptions},
        StorageFolder,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
use windows_future::{AsyncStatus, IAsyncOperation};

struct Apartment;
impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        // SAFETY: Called on a dedicated search worker. Exactly one successful
        // initialization is paired with Drop on this thread.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Local WinRT handles have already been dropped.
        unsafe {
            RoUninitialize();
        }
    }
}

struct Request<'a> {
    cancel: &'a AtomicBool,
    start: Instant,
}
impl Request<'_> {
    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if self.start.elapsed() >= Duration::from_secs(30) {
            return Err("Windows Search exceeded 30 seconds.".into());
        }
        Ok(())
    }

    fn wait<T: RuntimeType + 'static>(&self, operation: IAsyncOperation<T>) -> Result<T, String> {
        while operation.Status().map_err(unavailable)? == AsyncStatus::Started {
            if let Err(e) = self.check() {
                let _ = operation.Cancel();
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        operation.GetResults().map_err(unavailable)
    }
}

fn unavailable(e: windows::core::Error) -> String {
    format!("Windows Search unavailable ({:#010x}).", e.code().0)
}

pub(super) fn index(
    root: &str,
    term: Option<&str>,
    cancel: &AtomicBool,
    mut visit: impl FnMut(&Path) -> bool,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let _apartment = Apartment::enter().map_err(unavailable)?;
    let request = Request {
        cancel,
        start: Instant::now(),
    };
    let result = (|| {
        let folder = request.wait(
            StorageFolder::GetFolderFromPathAsync(&HSTRING::from(root.replace('/', "\\").as_str()))
                .map_err(unavailable)?,
        )?;
        if request.wait(folder.GetIndexedStateAsync().map_err(unavailable)?)?
            == IndexedState::NotIndexed
        {
            return Err("This folder is outside the Windows Search index.".into());
        }
        let options = QueryOptions::new().map_err(unavailable)?;
        options
            .SetFolderDepth(FolderDepth::Deep)
            .map_err(unavailable)?;
        options
            .SetIndexerOption(IndexerOption::OnlyUseIndexer)
            .map_err(unavailable)?;
        if let Some(word) = term {
            let Some(filter) = priority::content_filter(word) else {
                return Ok(());
            };
            options
                .SetApplicationSearchFilter(&HSTRING::from(filter.as_str()))
                .map_err(unavailable)?;
        }
        if !folder
            .AreQueryOptionsSupported(&options)
            .map_err(unavailable)?
        {
            return Err("Windows Search cannot query this folder.".into());
        }
        let items = folder
            .CreateItemQueryWithOptions(&options)
            .map_err(unavailable)?;
        let mut offset = 0u32;
        loop {
            request.check()?;
            let page = request.wait(items.GetItemsAsync(offset, 256).map_err(unavailable)?)?;
            let size = page.Size().map_err(unavailable)?;
            if size == 0 {
                return Ok(());
            }
            for i in 0..size {
                request.check()?;
                let value = page
                    .GetAt(i)
                    .and_then(|item| item.Path())
                    .map_err(unavailable)?;
                let file = value.to_os_string();
                let path = Path::new(&file);
                if path.starts_with(root) && !visit(path) {
                    return Ok(());
                }
            }
            offset = offset
                .checked_add(size)
                .ok_or("Too many Windows Search results.")?;
        }
    })();
    if cancel.load(Ordering::Relaxed) {
        Ok(())
    } else {
        result
    }
}

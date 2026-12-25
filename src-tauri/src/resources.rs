//! Foreground work has priority over maintenance. Sampling is lazy: there is
//! no resident monitor or timer when the indexer and statistics are unused.
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Foreground;
impl Foreground {
    pub(crate) fn begin() -> Self {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Foreground {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
pub(crate) fn searching() -> bool {
    ACTIVE.load(Ordering::Relaxed) != 0
}

#[derive(Default)]
pub(crate) struct Pressure(std::cell::Cell<Option<(Instant, bool)>>);
impl Pressure {
    pub(crate) fn high(&self) -> bool {
        if let Some((sample, value)) = self.0.get() {
            if sample.elapsed() < Duration::from_secs(2) {
                return value;
            }
        }
        let value = platform::pressure().unwrap_or(false);
        self.0.set(Some((Instant::now(), value)));
        value
    }
}

#[tauri::command]
pub(crate) fn process_memory() -> Option<u64> {
    platform::resident_bytes()
}

#[cfg(target_os = "macos")]
mod platform {
    pub(super) fn pressure() -> Option<bool> {
        let mut level: libc::c_int = 0;
        let mut size = std::mem::size_of_val(&level);
        // Read-only kernel indicator. Normal=1, warning=2, critical=4.
        let rc = unsafe {
            libc::sysctlbyname(
                c"kern.memorystatus_vm_pressure_level".as_ptr(),
                (&mut level as *mut libc::c_int).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (rc == 0).then_some(level & 6 != 0)
    }
    #[allow(deprecated)]
    pub(super) fn resident_bytes() -> Option<u64> {
        // mach_task_basic_info is a POD output buffer with the matching word count.
        unsafe {
            let mut info: libc::mach_task_basic_info = std::mem::zeroed();
            let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
            let rc = libc::task_info(
                libc::mach_task_self(),
                libc::MACH_TASK_BASIC_INFO,
                (&mut info as *mut libc::mach_task_basic_info).cast(),
                &mut count,
            );
            (rc == libc::KERN_SUCCESS).then_some(info.resident_size)
        }
    }
}
#[cfg(windows)]
mod platform {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetCurrentProcess,
    };
    pub(super) fn pressure() -> Option<bool> {
        // Windows expects the byte count in the first field of this output struct.
        unsafe {
            let mut info: MEMORYSTATUSEX = std::mem::zeroed();
            info.dwLength = std::mem::size_of_val(&info) as u32;
            (GlobalMemoryStatusEx(&mut info) != 0).then_some(info.dwMemoryLoad >= 93)
        }
    }
    pub(super) fn resident_bytes() -> Option<u64> {
        // The process pseudo-handle requires no cleanup.
        unsafe {
            let mut info: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            let size = std::mem::size_of_val(&info) as u32;
            info.cb = size;
            (K32GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size) != 0)
                .then_some(info.WorkingSetSize as u64)
        }
    }
}
#[cfg(target_os = "linux")]
mod platform {
    fn kib(data: &str, key: &str) -> Option<u64> {
        data.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    }
    pub(super) fn pressure() -> Option<bool> {
        let data = std::fs::read_to_string("/proc/meminfo").ok()?;
        Some(kib(&data, "MemAvailable:")? * 100 < kib(&data, "MemTotal:")? * 7)
    }
    pub(super) fn resident_bytes() -> Option<u64> {
        kib(
            &std::fs::read_to_string("/proc/self/status").ok()?,
            "VmRSS:",
        )?
        .checked_mul(1024)
    }
}
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod platform {
    pub(super) fn pressure() -> Option<bool> {
        None
    }
    pub(super) fn resident_bytes() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreground_releases_priority_and_pressure_samples_are_cached() {
        let work = Foreground::begin();
        assert!(searching());
        drop(work);
        assert!(!searching());
        let pressure = Pressure::default();
        pressure.0.set(Some((Instant::now(), true)));
        assert!(pressure.high());
        assert!(process_memory().is_some_and(|n| n > 0));
    }
}

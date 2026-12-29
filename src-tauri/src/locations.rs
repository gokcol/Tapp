use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::Manager;

#[derive(Serialize)]
pub struct Locations {
    home: Option<String>,
    documents: Option<String>,
    downloads: Option<String>,
    desktop: Option<String>,
    volumes: Vec<Volume>,
    available: Vec<String>,
}

#[derive(Serialize)]
struct Volume {
    path: String,
    name: String,
    startup: bool,
    external: bool,
}

fn existing(path: tauri::Result<PathBuf>) -> Option<String> {
    path.ok()
        .filter(|path| path.is_absolute() && path.is_dir())?
        .into_os_string()
        .into_string()
        .ok()
}

#[tauri::command]
pub async fn search_locations(
    app: tauri::AppHandle,
    folders: Option<Vec<String>>,
) -> Result<Locations, String> {
    // Reading volume metadata can block, especially when a drive is asleep.
    tauri::async_runtime::spawn_blocking(move || {
        let paths = app.path();
        let mut volumes = mounted_volumes();
        volumes.sort_by_key(|v| (!v.startup, v.external, v.name.to_lowercase()));
        let available = folders
            .unwrap_or_default()
            .into_iter()
            .take(20) // Up to ten favorites and ten recent folders.
            .filter(|s| Path::new(s).is_absolute() && Path::new(s).is_dir())
            .collect();
        Locations {
            home: existing(paths.home_dir()),
            documents: existing(paths.document_dir()),
            downloads: existing(paths.download_dir()),
            desktop: existing(paths.desktop_dir()),
            volumes,
            available,
        }
    })
    .await
    .map_err(|err| err.to_string())
}

#[cfg(target_os = "macos")]
fn mounted_volumes() -> Vec<Volume> {
    use objc2_foundation::{
        NSArray, NSFileManager, NSNumber, NSString, NSURLVolumeIsInternalKey,
        NSURLVolumeIsLocalKey, NSURLVolumeIsRemovableKey, NSURLVolumeLocalizedNameKey,
        NSVolumeEnumerationOptions,
    };
    objc2::rc::autoreleasepool(|_| {
        // These immutable Foundation keys are available on every supported macOS.
        let (local, internal, removable, label) = unsafe {
            (
                NSURLVolumeIsLocalKey,
                NSURLVolumeIsInternalKey,
                NSURLVolumeIsRemovableKey,
                NSURLVolumeLocalizedNameKey,
            )
        };
        let keys = NSArray::from_slice(&[local, internal, removable, label]);
        let mut volumes = vec![Volume {
            path: "/".into(),
            name: "/".into(),
            startup: true,
            external: false,
        }];
        let Some(urls) = NSFileManager::defaultManager()
            .mountedVolumeURLsIncludingResourceValuesForKeys_options(
                Some(&keys),
                NSVolumeEnumerationOptions::SkipHiddenVolumes,
            )
        else {
            return volumes;
        };
        for url in urls.to_vec() {
            let Some(path) = url.path().map(|p| p.to_string()) else {
                continue;
            };
            // Ignore APFS support volumes and the duplicate Data volume.
            if path != "/" && Path::new(&path).parent() != Some(Path::new("/Volumes")) {
                continue;
            }
            let Ok(values) = url.resourceValuesForKeys_error(&keys) else {
                continue;
            };
            let flag = |key| {
                values
                    .objectForKey(key)
                    .and_then(|v| v.downcast_ref::<NSNumber>().map(NSNumber::boolValue))
            };
            if flag(local) != Some(true) || !Path::new(&path).is_dir() {
                continue;
            }
            let name = values
                .objectForKey(label)
                .and_then(|v| v.downcast_ref::<NSString>().map(ToString::to_string))
                .unwrap_or_else(|| path.clone());
            if path == "/" {
                volumes[0].name = name;
            } else {
                volumes.push(Volume {
                    name,
                    path,
                    startup: false,
                    external: flag(removable) == Some(true) || flag(internal) == Some(false),
                });
            }
        }
        volumes
    })
}

#[cfg(windows)]
fn mounted_volumes() -> Vec<Volume> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Storage::FileSystem::{
            BusType1394, BusTypeFileBackedVirtual, BusTypeSd, BusTypeUnknown, BusTypeUsb,
            BusTypeVirtual, BusTypeiScsi, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        },
        System::{
            Diagnostics::Debug::{GetThreadErrorMode, SetThreadErrorMode, SEM_FAILCRITICALERRORS},
            WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
        },
    };
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let mut volumes = Vec::new();
    // Suppress the "insert disk" error dialog on empty card readers for this
    // worker only. The strings are NUL-terminated and buffers sized in WCHARs.
    let previous = unsafe { GetThreadErrorMode() };
    unsafe { SetThreadErrorMode(previous | SEM_FAILCRITICALERRORS, null_mut()) };
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let drive = format!("{}:", (b'A' + i) as char);
        let path = format!("{drive}\\");
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if !matches!(kind, DRIVE_FIXED | DRIVE_REMOVABLE) {
            continue;
        }
        let mut label = [0u16; 261];
        let ready = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            )
        };
        if ready == 0 {
            continue;
        }
        let startup = drive.eq_ignore_ascii_case(&system);
        // Several USB disks report DRIVE_FIXED, so check their transport too.
        let bus = storage_bus(&drive).unwrap_or(BusTypeUnknown);
        if !startup && [BusTypeVirtual, BusTypeFileBackedVirtual, BusTypeiScsi].contains(&bus) {
            continue;
        }
        let external = !startup
            && (kind == DRIVE_REMOVABLE || [BusTypeUsb, BusType1394, BusTypeSd].contains(&bus));
        let end = label.iter().position(|n| *n == 0).unwrap_or(label.len());
        let name = if end == 0 {
            drive
        } else {
            String::from_utf16_lossy(&label[..end])
        };
        volumes.push(Volume {
            name,
            path,
            startup,
            external,
        });
    }
    unsafe { SetThreadErrorMode(previous, null_mut()) };
    volumes
}

#[cfg(windows)]
fn storage_bus(drive: &str) -> Option<i32> {
    use std::{
        mem::{offset_of, size_of_val},
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::{
            Ioctl::{
                PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY,
                STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
            },
            IO::DeviceIoControl,
        },
    };
    let device: Vec<_> = format!(r"\\.\{drive}").encode_utf16().chain([0]).collect();
    // Query metadata only, with zero read/write access. Both buffers remain
    // live for the synchronous ioctl, and the handle is closed on either result.
    let handle = unsafe {
        CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut output = [0u8; 4096];
    let mut count = 0;
    let ok = unsafe {
        let ok = DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            std::ptr::from_ref(&query).cast(),
            size_of_val(&query) as u32,
            output.as_mut_ptr().cast(),
            output.len() as u32,
            &mut count,
            null_mut(),
        );
        CloseHandle(handle);
        ok
    };
    const BUS: usize = offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType);
    if ok == 0 || (count as usize) < BUS + 4 {
        return None;
    }
    Some(i32::from_le_bytes(output[BUS..BUS + 4].try_into().ok()?))
}

#[cfg(target_os = "linux")]
fn mounted_volumes() -> Vec<Volume> {
    let mut volumes = vec![Volume {
        path: "/".into(),
        name: "/".into(),
        startup: true,
        external: false,
    }];
    let info = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    for line in info.lines() {
        let Some((device, path)) = linux_mount(line) else {
            continue;
        };
        let mount = Path::new(&path);
        if volumes.iter().any(|v| v.path == path) || !mount.is_dir() {
            continue;
        }
        let external = std::fs::canonicalize(format!("/sys/dev/block/{device}"))
            .map(|block| {
                block.ancestors().any(|node| {
                    let name = node.file_name().unwrap_or_default().to_string_lossy();
                    name.starts_with("usb")
                        || name.starts_with("thunderbolt")
                        || std::fs::read_to_string(node.join("removable"))
                            .is_ok_and(|s| s.trim() == "1")
                })
            })
            .unwrap_or_else(|_| mount.starts_with("/media") || mount.starts_with("/run/media"));
        let name = mount
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        volumes.push(Volume {
            path,
            name,
            startup: false,
            external,
        });
    }
    volumes
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn linux_mount_path(path: &str) -> String {
    // mountinfo escapes spaces, tabs, newlines and literal backslashes. Decode
    // the backslashes last so a literal "\040" stays part of the folder name.
    path.replace(r"\040", " ")
        .replace(r"\011", "\t")
        .replace(r"\012", "\n")
        .replace(r"\134", "\\")
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn linux_mount(line: &str) -> Option<(&str, String)> {
    let (before, after) = line.split_once(" - ")?;
    let mut fields = before.split_ascii_whitespace();
    let device = fields.nth(2)?;
    let root = fields.next()?;
    let path = linux_mount_path(fields.next()?);
    let mut fs = after.split_ascii_whitespace();
    let kind = fs.next()?;
    let source = fs.next()?.strip_prefix("/dev/")?;
    let mount = Path::new(&path);
    if !path.starts_with('/')
        || path == "/"
        || (root != "/" && kind != "btrfs")
        || ["loop", "ram", "zram"]
            .iter()
            .any(|s| source.starts_with(s))
        || [
            "/proc",
            "/sys",
            "/dev",
            "/boot",
            "/snap",
            "/var/lib/docker",
            "/var/lib/containers",
            "/var/lib/kubelet",
        ]
        .iter()
        .any(|p| mount.starts_with(p))
        || (mount.starts_with("/run") && !mount.starts_with("/run/media"))
    {
        return None;
    }
    Some((device, path))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn mounted_volumes() -> Vec<Volume> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_mounts_include_separate_home_and_escaped_external_paths() {
        assert_eq!(
            linux_mount("41 19 0:34 /@home /home rw - btrfs /dev/sda1 rw"),
            Some(("0:34", "/home".into()))
        );
        assert_eq!(
            linux_mount(
                r"12 1 8:2 / /run/media/A/My\040files\134040 rw shared:5 - exfat /dev/sdb1 rw"
            ),
            Some(("8:2", r"/run/media/A/My files\040".into()))
        );
    }

    #[test]
    fn ignores_network_system_loop_and_duplicate_mounts() {
        for line in [
            "12 1 8:1 / / rw - ext4 /dev/sda1 rw",
            "12 1 0:3 / /mnt/share rw - nfs host:/data rw",
            "12 1 0:4 / /proc rw - proc proc rw",
            "12 1 0:4 / /boot/efi rw - vfat /dev/sda2 rw",
            "12 1 0:4 / /mnt/image ro - ext4 /dev/loop0 ro",
            "12 1 8:1 /home/me /mnt/mirror rw - ext4 /dev/sda1 rw",
            "malformed",
        ] {
            assert!(linux_mount(line).is_none(), "{line}");
        }
    }

    #[test]
    fn startup_disk_is_an_existing_absolute_directory() {
        let volumes = mounted_volumes();
        let startup: Vec<_> = volumes.iter().filter(|v| v.startup).collect();
        assert_eq!(startup.len(), 1);
        let root = Path::new(&startup[0].path);
        assert!(root.is_absolute() && root.is_dir() && !startup[0].external);
    }
}

//! Document cache locations are independent of the filename catalog. Snapshot
//! mount boundaries once per connection, never probe a disk for each document.
use super::policy::{DocumentCache, Policy};
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};

#[derive(Debug)]
pub(crate) enum Scope {
    Legacy,
    Off,
    Folders(HashSet<PathBuf>),
    Disk {
        root: PathBuf,
        excluded: Vec<PathBuf>,
    },
}

pub(super) fn valid(path: &Path) -> bool {
    path.is_absolute()
        && !path.as_os_str().as_encoded_bytes().contains(&0)
        && path.components().all(|component| match component {
            Component::ParentDir | Component::CurDir => false,
            #[cfg(windows)]
            Component::Prefix(prefix) => {
                use std::path::Prefix::*;
                matches!(
                    prefix.kind(),
                    Disk(_) | VerbatimDisk(_) | UNC(..) | VerbatimUNC(..)
                )
            }
            #[cfg(windows)]
            Component::Normal(name) => {
                let bytes = name.as_encoded_bytes();
                !matches!(bytes.last(), Some(b' ' | b'.'))
                    && !bytes.iter().any(|&b| matches!(b, b':' | b'/' | b'\\'))
            }
            _ => true,
        })
}

impl DocumentCache {
    pub(super) fn validate(&self) -> Result<(), String> {
        let paths = match self {
            Self::Off => return Ok(()),
            Self::Folders { folders } => folders.as_slice(),
            Self::Disk { disk } => std::slice::from_ref(disk),
        };
        if paths.iter().map(String::len).sum::<usize>() > 1024 * 1024
            || !paths.iter().all(|p| valid(Path::new(p)))
        {
            return Err(
                "Choose absolute document cache locations without parent traversal.".into(),
            );
        }
        Ok(())
    }

    pub(crate) fn compile(&self) -> Result<Scope, String> {
        self.validate()?;
        Ok(match self {
            Self::Off => Scope::Off,
            Self::Folders { folders } if folders.is_empty() => Scope::Off,
            Self::Folders { folders } => {
                Scope::Folders(folders.iter().map(PathBuf::from).collect())
            }
            Self::Disk { disk } => {
                let root = PathBuf::from(disk);
                let excluded = nested_mounts(&root)
                    .ok_or("Choose an available mounted disk for document caching.")?;
                Scope::Disk { root, excluded }
            }
        })
    }
}

impl Policy {
    // A disconnected disk must not enable caching everywhere or prevent name
    // searches. Destructive maintenance uses compile() directly and propagates
    // errors instead of treating an unavailable disk as an empty selection.
    pub(crate) fn document_scope(&self) -> Scope {
        self.document_cache
            .as_ref()
            .map_or(Scope::Legacy, |c| c.compile().unwrap_or(Scope::Off))
    }
}

impl Scope {
    pub(crate) fn documents_enabled(&self) -> bool {
        !matches!(self, Self::Off)
    }

    pub(crate) fn allows_document(&self, path: &Path) -> bool {
        match self {
            Self::Legacy => true,
            Self::Off => false,
            Self::Folders(roots) => valid(path) && path.ancestors().any(|a| roots.contains(a)),
            Self::Disk { root, excluded } => {
                valid(path)
                    && path.starts_with(root)
                    && !excluded.iter().any(|mount| below_mount(path, mount))
            }
        }
    }

    pub(crate) fn intersects(&self, roots: &[String]) -> bool {
        self.documents_enabled()
            && roots
                .iter()
                .any(|root| self.intersects_root(Path::new(root)))
    }

    pub(super) fn intersects_root(&self, root: &Path) -> bool {
        self.allows_document(root)
            || (valid(root)
                && match self {
                    Self::Folders(folders) => folders.iter().any(|folder| folder.starts_with(root)),
                    Self::Disk { root: disk, .. } => {
                        disk.starts_with(root) && !crate::search::system_tree(root, disk)
                    }
                    _ => false,
                })
    }
}

fn below_mount(path: &Path, mount: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        let mut components = path.components();
        mount.components().all(|m| {
            components
                .next()
                .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(m.as_os_str()))
        })
    } else {
        path.starts_with(mount)
    }
}

#[cfg(target_os = "macos")]
fn nested_mounts(root: &Path) -> Option<Vec<PathBuf>> {
    use std::{
        ffi::{CStr, OsStr},
        os::unix::ffi::OsStrExt,
    };
    let startup = root == Path::new("/");
    if !startup && root.parent() != Some(Path::new("/Volumes")) {
        return None;
    }
    // NOWAIT reads cached mount records, including hidden and remote mounts.
    // Use our own zeroed buffer, not the shared static buffer of getmntinfo.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if !(1..=65_536).contains(&count) {
        return None;
    }
    let mut mounts: Vec<libc::statfs> = vec![unsafe { std::mem::zeroed() }; count as usize + 8];
    let size = std::mem::size_of_val(&mounts[..]).try_into().ok()?;
    let n = unsafe { libc::getfsstat(mounts.as_mut_ptr(), size, libc::MNT_NOWAIT) };
    if n <= 0 || n as usize >= mounts.len() {
        return None;
    }
    let mut found = false;
    let mut excluded = Vec::new();
    if startup {
        // The Data volume's normal /Users paths are part of the startup disk.
        excluded.extend(["/Volumes", "/System/Volumes", "/net"].map(PathBuf::from));
    }
    for mount in &mounts[..n as usize] {
        let name = &mount.f_mntonname;
        // f_mntonname is an inline array of C chars. Bound the NUL search.
        let bytes = unsafe { std::slice::from_raw_parts(name.as_ptr().cast::<u8>(), name.len()) };
        let path = Path::new(OsStr::from_bytes(
            CStr::from_bytes_until_nul(bytes).ok()?.to_bytes(),
        ));
        if path == root {
            found = true;
        } else if path.starts_with(root) && !excluded.iter().any(|p| path.starts_with(p)) {
            excluded.push(path.to_owned());
        }
    }
    found.then_some(excluded)
}

#[cfg(target_os = "linux")]
fn nested_mounts(root: &Path) -> Option<Vec<PathBuf>> {
    use crate::locations::{linux_mount, linux_mount_path};
    let info = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let mut found = false;
    let mut excluded = Vec::new();
    for line in info.lines() {
        let mount = PathBuf::from(linux_mount_path(line.split_ascii_whitespace().nth(4)?));
        if mount == root {
            found = root == Path::new("/") || linux_mount(line).is_some();
        } else if mount.starts_with(root) {
            // Network, bind and virtual mounts also delimit the selected disk.
            excluded.push(mount);
        }
    }
    // Linux often reports hundreds of sysfs mounts nested under /sys.
    excluded.sort_unstable();
    excluded.dedup_by(|child, parent| child.starts_with(&*parent));
    found.then_some(excluded)
}

#[cfg(windows)]
fn nested_mounts(root: &Path) -> Option<Vec<PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::Prefix};
    use windows_sys::Win32::{
        Foundation::{
            GetLastError, ERROR_FILE_NOT_FOUND, ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED,
            ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE,
        },
        Storage::FileSystem::{
            FindFirstVolumeMountPointW, FindNextVolumeMountPointW, FindVolumeMountPointClose,
            GetDriveTypeW,
        },
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    };
    let Component::Prefix(p) = root.components().next()? else {
        return None;
    };
    let Prefix::Disk(letter) = p.kind() else {
        return None;
    };
    if root.parent().is_some() {
        return None;
    }
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    let mut buf = vec![0u16; 32768];
    let mut excluded = Vec::new();
    // Inputs are NUL-terminated; buf holds the full maximum Windows path.
    unsafe {
        if !matches!(GetDriveTypeW(drive.as_ptr()), DRIVE_FIXED | DRIVE_REMOVABLE) {
            return None;
        }
        let handle = FindFirstVolumeMountPointW(drive.as_ptr(), buf.as_mut_ptr(), buf.len() as u32);
        if handle == INVALID_HANDLE_VALUE {
            // Filesystems without directory mount points have none to exclude.
            return matches!(
                GetLastError(),
                ERROR_NO_MORE_FILES
                    | ERROR_FILE_NOT_FOUND
                    | ERROR_NOT_SUPPORTED
                    | ERROR_INVALID_FUNCTION
            )
            .then_some(excluded);
        }
        let complete = loop {
            let Some(end) = buf.iter().position(|&ch| ch == 0) else {
                break false;
            };
            excluded.push(root.join(OsString::from_wide(&buf[..end])));
            if FindNextVolumeMountPointW(handle, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                break GetLastError() == ERROR_NO_MORE_FILES;
            }
        };
        FindVolumeMountPointClose(handle);
        complete.then_some(excluded)
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn nested_mounts(_: &Path) -> Option<Vec<PathBuf>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::content::local::{Document, Index, Lookup, FILE, TEST_INDEX};
    use serde_json::json;

    #[test]
    fn document_cache_policy_preserves_legacy_and_rejects_invalid_locations() {
        let legacy: Policy = serde_json::from_str("{}").unwrap();
        assert!(legacy.document_scope().documents_enabled());
        for request in [
            json!({"mode":"off"}),
            json!({"mode":"folders","folders":[]}),
        ] {
            let p: Policy = serde_json::from_value(json!({"document_cache": request})).unwrap();
            p.exclusions().unwrap();
            assert!(!p.document_scope().documents_enabled());
        }
        assert!(
            serde_json::from_value::<Policy>(json!({"document_cache":{"mode":"unknown"}})).is_err()
        );
        let root = std::env::temp_dir();
        for path in [
            PathBuf::from("relative"),
            root.join("../escape"),
            root.join("bad\0path"),
        ] {
            let cache = DocumentCache::Folders {
                folders: vec![path.to_string_lossy().into_owned()],
            };
            assert!(cache.compile().is_err());
        }
        let missing = DocumentCache::Disk {
            disk: root
                .join("not-a-mounted-disk")
                .to_string_lossy()
                .into_owned(),
        };
        assert!(missing.compile().is_err());
        let p = Policy {
            document_cache: Some(missing),
            ..Default::default()
        };
        assert!(!p.document_scope().documents_enabled());
    }

    #[test]
    fn document_cache_folder_boundaries_and_nested_mounts() {
        let root = std::env::temp_dir();
        let chosen = root.join("Work");
        let other = root.join("Work2");
        let folders = DocumentCache::Folders {
            folders: vec![chosen.to_string_lossy().into_owned()],
        }
        .compile()
        .unwrap();
        assert!(folders.intersects(&[root.to_string_lossy().into_owned()]));
        assert!(folders.allows_document(&chosen.join("sub/notes.txt")));
        assert!(!folders.intersects(&[other.to_string_lossy().into_owned()]));
        assert!(!folders.allows_document(&other.join("notes.txt")));
        assert!(!folders.allows_document(&chosen.join("../Work2/notes.txt")));
        let disk = Scope::Disk {
            root,
            excluded: vec![other.clone()],
        };
        assert!(disk.allows_document(&chosen.join("notes.txt")));
        assert!(!disk.allows_document(&other.join("notes.txt")));
        assert!(!disk.allows_document(&chosen.join("../Work2/notes.txt")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn document_cache_startup_disk_includes_users_but_not_other_volumes() {
        let disk = DocumentCache::Disk { disk: "/".into() }.compile().unwrap();
        assert!(disk.allows_document(Path::new("/Users/Example/notes.txt")));
        assert!(!disk.allows_document(Path::new("/Volumes/External/notes.txt")));
        assert!(!disk.allows_document(Path::new("/volumes/External/notes.txt")));
        assert!(!disk.allows_document(Path::new("/System/Volumes/Data/Volumes/External/notes.txt")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn document_cache_startup_disk_excludes_virtual_mounts() {
        let disk = DocumentCache::Disk { disk: "/".into() }.compile().unwrap();
        assert!(!disk.allows_document(Path::new("/proc/self/status")));
        assert!(!disk.allows_document(Path::new("/sys/devices/a")));
    }

    #[cfg(windows)]
    #[test]
    fn document_cache_distinguishes_drive_roots_and_directory_mounts() {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let root = PathBuf::from(format!(r"{drive}\"));
        let disk = DocumentCache::Disk {
            disk: root.to_string_lossy().into_owned(),
        }
        .compile()
        .unwrap();
        assert!(disk.allows_document(&root.join("Users/Example/test.txt")));
        assert!(!disk.allows_document(Path::new(r"\\SERVER\test\a.txt")));
        assert!(!disk.allows_document(&root.join(r"Work\.. \other.txt")));
        let disk = Scope::Disk {
            root: root.clone(),
            excluded: vec![root.join("USB")],
        };
        assert!(!disk.allows_document(&root.join("usb/sample.docx")));
    }

    #[test]
    fn document_cache_off_gates_existing_rows_vectors_and_new_writes() {
        let _guard = TEST_INDEX.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("first.txt");
        let db = temp.path().join(FILE);
        let mut doc = Document::empty();
        doc.text.push_str("sample text");
        let index = Index::connect(&db, None, &Policy::default()).unwrap();
        index.store(&path, "stamp", &doc);
        index.save_passages(&path, "stamp", b"passage");
        index.finish();
        drop(index);
        let disabled = Policy {
            document_cache: Some(DocumentCache::Off),
            ..Policy::default()
        };
        let off = Index::connect(&db, Some("sam".into()), &disabled).unwrap();
        assert!(!off.documents_enabled());
        assert!(off.candidates.is_none());
        assert!(matches!(off.lookup(&path, "stamp"), Lookup::Miss));
        assert!(!off.current(&path, "stamp").unwrap());
        assert!(off.passages(&path, "stamp").is_none());
        off.save_passages(&path, "stamp", b"changed");
        off.store(&path, "new stamp", &doc);
        off.finish();
        drop(off);
        let index = Index::connect(&db, None, &Policy::default()).unwrap();
        assert!(index.current(&path, "stamp").unwrap());
        assert_eq!(index.passages(&path, "stamp").unwrap(), b"passage");
    }
}

//! Optional, purely lexical index exclusions. OS roots only match at the
//! filesystem root, so a project named "Windows" or "System" elsewhere stays.
use std::{ffi::OsStr, path::Path};

fn named(name: &OsStr, names: &[&str]) -> bool {
    names.iter().any(|candidate| {
        name.as_encoded_bytes()
            .eq_ignore_ascii_case(candidate.as_bytes())
    })
}

pub(super) fn excluded(path: &Path, dir: bool) -> bool {
    if !dir
        && path.file_name().is_some_and(|name| {
            named(
                name,
                &[
                    ".DS_Store",
                    "desktop.ini",
                    "Thumbs.db",
                    "ehthumbs.db",
                    "pagefile.sys",
                    "hiberfil.sys",
                    "swapfile.sys",
                ],
            )
        })
    {
        return true;
    }
    let folders = if dir {
        path
    } else {
        path.parent().unwrap_or_else(|| Path::new(""))
    };
    system_root(folders)
        || folders.ancestors().any(|folder| {
            crate::search::trash_dir(folder)
                || folder.file_name().is_some_and(|name| {
                    named(
                        name,
                        &[
                            ".Spotlight-V100",
                            ".fseventsd",
                            ".TemporaryItems",
                            "lost+found",
                            "System Volume Information",
                        ],
                    )
                })
        })
}

#[cfg(windows)]
fn system_root(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(drive)) = parts.next() else {
        return false;
    };
    matches!(drive.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        && parts.next() == Some(Component::RootDir)
        && parts.next().is_some_and(|part| {
            named(
                part.as_os_str(),
                &[
                    "Windows",
                    "Program Files",
                    "Program Files (x86)",
                    "ProgramData",
                    "Recovery",
                ],
            )
        })
}

#[cfg(not(windows))]
fn system_root(path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix("/") else {
        return false;
    };
    let mut parts = relative.iter();
    let Some(first) = parts.next() else {
        return false;
    };
    match first.to_str() {
        Some(
            "bin" | "boot" | "dev" | "etc" | "lib" | "lib64" | "proc" | "run" | "sbin" | "sys"
            | "usr",
        ) => true,
        Some("var") => matches!(
            parts.next().and_then(OsStr::to_str),
            Some("cache" | "lib" | "log" | "run")
        ),
        #[cfg(target_os = "macos")]
        Some("private") => match parts.next().and_then(OsStr::to_str) {
            Some("etc") => true,
            Some("var") => matches!(
                parts.next().and_then(OsStr::to_str),
                Some("db" | "log" | "vm")
            ),
            _ => false,
        },
        _ => cfg!(target_os = "macos") && named(first, &["System", "Library"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_metadata_is_matched_by_component_and_kind() {
        for file in [".DS_Store", "thumbs.DB", "DESKTOP.ini", "hiberfil.sys"] {
            assert!(excluded(Path::new(file), false));
            assert!(!excluded(Path::new(file), true));
        }
        for folder in [
            ".Spotlight-V100",
            "$RECYCLE.BIN",
            "System Volume Information",
            "lost+found",
        ] {
            assert!(excluded(Path::new(folder), true));
            assert!(excluded(&Path::new(folder).join("sub/document.pdf"), false));
        }
        assert!(!excluded(Path::new("Notes/Thumbs.db.bak"), false));
        assert!(!excluded(
            Path::new("Notes/System Volume Information 2"),
            true
        ));
    }

    #[cfg(windows)]
    #[test]
    fn windows_system_folders_are_drive_relative() {
        assert!(excluded(
            Path::new(r"C:\WINDOWS\System32\kernel32.dll"),
            false
        ));
        assert!(excluded(Path::new(r"D:\Program Files (x86)"), true));
        assert!(!excluded(Path::new(r"C:\Work\Windows\notes.txt"), false));
        assert!(!excluded(Path::new(r"C:\Windows notes"), true));
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_system_folders_are_root_relative() {
        assert!(excluded(Path::new("/usr/bin"), true));
        assert!(excluded(Path::new("/var/cache/index.json"), false));
        assert!(!excluded(Path::new("/work/usr/bin"), true));
        assert!(!excluded(Path::new("/var/cache2"), true));
        #[cfg(target_os = "macos")]
        {
            assert!(excluded(Path::new("/System/Library"), true));
            assert!(excluded(Path::new("/private/var/db/x"), false));
            assert!(!excluded(
                Path::new("/Users/A/Library/Mobile Documents"),
                true
            ));
        }
    }
}

use semver::Version;
use serde::Deserialize;
use std::{
    env::consts::{ARCH, OS},
    time::Duration,
};

const API: &str = "https://api.github.com/repos/gokcol/Tapp/releases?per_page=10";
const RELEASES: &str = "https://github.com/gokcol/Tapp/releases";
const MAX_RESPONSE: usize = 1024 * 1024;
const OFFLINE: &str = "Could not reach GitHub. Check your connection and try again.";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    state: String,
    size: u64,
}

fn stable(text: &str) -> Option<Version> {
    let v = Version::parse(text).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some(v)
}

pub(super) fn page(version: Option<&str>) -> Result<String, String> {
    match version {
        None => Ok(RELEASES.into()),
        Some(s) => stable(s)
            .map(|v| format!("{RELEASES}/tag/v{v}"))
            .ok_or_else(|| "Check for updates again to refresh the release link.".into()),
    }
}

fn suffixes(os: &str, arch: &str) -> &'static [&'static str] {
    match (os, arch) {
        ("macos", "aarch64") => &["macos-arm64.zip"],
        ("macos", "x86_64") => &["macos-x64.zip"],
        ("windows", "x86_64") => &["windows-x64-setup.exe"],
        ("windows", "aarch64") => &["windows-arm64-setup.exe"],
        ("linux", "x86_64") => &["linux-amd64.AppImage", "linux-amd64.deb"],
        ("linux", "aarch64") => &["linux-arm64.AppImage", "linux-arm64.deb"],
        _ => &[],
    }
}

fn latest(bytes: &[u8], suffixes: &[&str]) -> Result<Version, String> {
    let list: Vec<Release> = serde_json::from_slice(bytes)
        .map_err(|_| "Could not read GitHub’s release information. Try again later.")?;
    list.into_iter()
        .filter(|r| {
            !r.draft && !r.prerelease && r.published_at.as_ref().is_some_and(|s| !s.is_empty())
        })
        .filter_map(|r| {
            let v = stable(r.tag_name.strip_prefix('v')?)?;
            let compatible = suffixes.iter().any(|suffix| {
                let name = format!("Tapp-Find-{v}-{suffix}");
                let url = format!("{RELEASES}/download/v{v}/{name}");
                r.assets.iter().any(|a| {
                    a.state == "uploaded"
                        && a.size > 0
                        && a.name == name
                        && a.browser_download_url == url
                })
            });
            compatible.then_some(v)
        })
        .max()
        .ok_or_else(|| "No published download for this platform was found on GitHub.".into())
}

async fn fetch() -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent(concat!("Tapp-Find/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "Could not start the GitHub update check.")?;
    let mut response = client
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    match response.status().as_u16() {
        200 => (),
        403 | 429 => return Err("GitHub’s request limit was reached. Try again later.".into()),
        _ => return Err("GitHub could not provide release information. Try again later.".into()),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE {
            return Err("GitHub’s release information is too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) async fn check(installed: &str) -> Result<Option<String>, String> {
    let current = stable(installed).ok_or("Could not read the installed version.")?;
    let candidate = latest(&fetch().await?, suffixes(OS, ARCH))?;
    Ok((candidate > current).then(|| candidate.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(v: &str, suffix: &str) -> serde_json::Value {
        let name = format!("Tapp-Find-{v}-{suffix}");
        json!({"tag_name":format!("v{v}"), "draft":false, "prerelease":false, "published_at":"2026-12-28",
            "assets":[{"browser_download_url":format!("{RELEASES}/download/v{v}/{name}"),
            "name":name,"state":"uploaded","size":42}]})
    }

    #[test]
    fn only_public_stable_compatible_downloads_count() {
        for (os, arch, suffix) in [
            ("macos", "aarch64", "macos-arm64.zip"),
            ("windows", "x86_64", "windows-x64-setup.exe"),
            ("linux", "x86_64", "linux-amd64.deb"),
            ("linux", "x86_64", "linux-amd64.AppImage"),
        ] {
            let release = || fixture("3.0.0", suffix);
            let mut draft = release();
            draft["draft"] = true.into();
            let mut pre = release();
            pre["prerelease"] = true.into();
            let mut empty = release();
            empty["assets"][0]["size"] = 0.into();
            let mut pending = release();
            pending["assets"][0]["state"] = "new".into();
            let mut unpublished = release();
            unpublished["published_at"] = serde_json::Value::Null;
            let mut wrong_url = release();
            wrong_url["assets"][0]["browser_download_url"] = "https://example.org/test".into();
            let list = vec![
                draft,
                pre,
                empty,
                pending,
                unpublished,
                wrong_url,
                fixture("4.0.0-beta", suffix),
                fixture("4.1.0+unsafe", suffix),
                fixture("3.0.0", "windows-arm64-setup.exe"),
                fixture("2.10.0", suffix),
                fixture("2.9.9", suffix),
            ];
            let bytes = serde_json::to_vec(&list).unwrap();
            assert_eq!(
                latest(&bytes, suffixes(os, arch)).unwrap(),
                Version::new(2, 10, 0)
            );
            assert!(latest(&bytes, suffixes("macos", "x86_64")).is_err());
        }
    }

    #[test]
    fn missing_data_is_not_a_successful_check_and_urls_are_fixed() {
        for bytes in ["[]", "null", "[{}]", "{"] {
            assert!(latest(bytes.as_bytes(), suffixes(OS, ARCH)).is_err());
        }
        for text in [
            "https://example.com",
            "1.2.3/path",
            "1.2.3+hi",
            "v1.2.3",
            "1.2",
            "1.0.0-beta",
        ] {
            assert!(page(Some(text)).is_err());
        }
        assert_eq!(page(None).unwrap(), RELEASES);
        assert_eq!(
            page(Some("2.2.1")).unwrap(),
            format!("{RELEASES}/tag/v2.2.1")
        );
    }

    #[test]
    #[ignore = "Requests the public GitHub release feed"]
    fn live_github_feed() {
        let bytes = tauri::async_runtime::block_on(fetch()).unwrap();
        println!("{} bytes", bytes.len());
        for (os, arch) in [
            ("macos", "aarch64"),
            ("windows", "x86_64"),
            ("linux", "x86_64"),
        ] {
            println!(
                "{os} {arch} {}",
                latest(&bytes, suffixes(os, arch)).unwrap()
            );
        }
    }
}

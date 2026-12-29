//! Product links are chosen here, never supplied by a release feed or webview.
pub(super) const REPOSITORY: &str = "https://github.com/gokcol/Tapp";

// No verified Tapp Find listing on the Mac App Store yet. Do not substitute a
// bundle identifier or another product's App Store ID.
#[cfg(target_os = "macos")]
pub(super) const APPLE_ID: Option<&str> = None;

#[cfg(any(target_os = "macos", test))]
pub(super) fn apple_listing(id: Option<&str>) -> Option<String> {
    let id = id.filter(|s| !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))?;
    id.parse::<u64>().ok()?;
    Some(format!("https://apps.apple.com/app/id{id}"))
}

#[cfg(any(all(target_os = "macos", feature = "mac-app-store"), test))]
pub(super) fn open_apple(
    id: Option<&str>,
    review: bool,
    mut open: impl FnMut(String) -> Result<(), String>,
) -> Result<(), String> {
    let url = apple_listing(id).ok_or("Tapp Find has no published Mac App Store listing.")?;
    if review && open(format!("{url}?action=write-review")).is_ok() {
        return Ok(());
    }
    open(url)
}

// The MSIX packager reads this exact metadata file, including the original
// Calico Sleuth identity retained after the product was renamed.
#[cfg(any(windows, test))]
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MicrosoftProduct<'a> {
    store_id: &'a str,
    identity_name: &'a str,
    publisher: &'a str,
}

#[cfg(any(windows, test))]
pub(super) fn microsoft() -> Result<MicrosoftProduct<'static>, String> {
    let metadata = include_str!("../../../packaging/windows/msix/product.json");
    serde_json::from_str(metadata)
        .map_err(|_| "Could not read Tapp Find’s Microsoft Store identity.".into())
}

#[cfg(any(windows, test))]
impl MicrosoftProduct<'_> {
    pub fn eligible(
        &self,
        name: &str,
        publisher: &str,
        store_signed: bool,
        development: bool,
    ) -> bool {
        store_signed && !development && name == self.identity_name && publisher == self.publisher
    }

    pub fn open(&self, review: bool, mut launch: impl FnMut(String) -> bool) -> Result<(), String> {
        let id = self.store_id;
        if (review && launch(format!("ms-windows-store://review/?ProductId={id}")))
            || launch(format!("ms-windows-store://pdp/?ProductId={id}"))
            || launch(format!("https://apps.microsoft.com/detail/{id}"))
        {
            Ok(())
        } else {
            Err("Could not open Microsoft Store. Find Tapp Find in your Store library.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_identity_is_tapp_find_and_only_store_installs_are_eligible() {
        let product = microsoft().unwrap();
        let name = "OrhanGkl.CalicoSleuth";
        let publisher = "CN=A9F0208B-CC43-472D-AE82-9FE4556DC935";
        assert!(product.eligible(name, publisher, true, false));
        assert!(!product.eligible("CalicoSleuth.PackagingTest", publisher, true, false));
        assert!(!product.eligible(name, "CN=other", true, false));
        assert!(!product.eligible(name, publisher, false, false));
        assert!(!product.eligible(name, publisher, true, true));
    }

    #[test]
    fn windows_review_falls_back_only_to_tapp_find_store_pages() {
        let product = microsoft().unwrap();
        let mut attempts = Vec::new();
        product
            .open(true, |url| {
                attempts.push(url);
                attempts.len() == 3
            })
            .unwrap();
        assert_eq!(
            attempts,
            [
                "ms-windows-store://review/?ProductId=9P6GJDKZ9FDM",
                "ms-windows-store://pdp/?ProductId=9P6GJDKZ9FDM",
                "https://apps.microsoft.com/detail/9P6GJDKZ9FDM",
            ]
        );
        assert!(product
            .open(false, |url| {
                assert!(!url.contains("review"));
                false
            })
            .is_err());
    }

    #[test]
    fn apple_requires_a_published_numeric_id() {
        for id in [
            None,
            Some(""),
            Some("0"),
            Some("00000"),
            Some("123456789012345678901234567890"),
            Some("com.gokcol.myfind"),
            Some("1?redirect"),
        ] {
            assert!(open_apple(id, true, |_| panic!("unexpected browser request")).is_err());
        }
        let mut attempts = Vec::new();
        open_apple(Some("1234567890"), true, |url| {
            attempts.push(url);
            if attempts.len() == 1 {
                Err("Review failed".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(
            attempts,
            [
                "https://apps.apple.com/app/id1234567890?action=write-review",
                "https://apps.apple.com/app/id1234567890"
            ]
        );
    }
}

# Microsoft Store release

Tapp Find uses the same unsigned MSIX submission approach as 7TXT and Bediz. Microsoft signs the package after certification. The unsigned MSIX is for Partner Center upload, not a direct-download installer.

- Reserved name: Tapp Find
- Store ID: 9P6GJDKZ9FDM
- Identity: OrhanGkl.CalicoSleuth
- Publisher: CN=A9F0208B-CC43-472D-AE82-9FE4556DC935
- Publisher display name: Orhan Gökçöl
- Next application version (package verified): 1.0.0
- Next Store package version (package verified): 1.1.0.0 (independent four-part version, advancing beyond 1.0.4.0)
- Target: Windows 11 x64, using its system Evergreen WebView2 runtime
- Capability: runFullTrust, required for the native desktop filesystem search and Windows Search integration
- Privacy URL: https://github.com/gokcol/Tapp/blob/main/PRIVACY.md
- Support URL: https://github.com/gokcol/Tapp/issues

The package uses standard MSIX virtualization. Store and direct-download installations may have separate local settings. No background task, startup registration, network service, or additional capability is requested.

Tapp Find was reserved for this existing product on 22 November 2026. The package identity and Store ID are retained from Calico Sleuth. Version 0.1.3 uses the new display name, listing text, and Windows screenshots.

## Version 1.0 preparation — 11 December 2026

Version 1.0.0 (MSIX 1.1.0.0) was built and validated at commit `9fba3abbd76b201a99136bad069772e5da1d9ca8`. [Windows/Linux CI](https://github.com/gokcol/Tapp/actions/runs/48769373031) passed, including packaged Windows activation, favorites, recent folders, filtering, compact rows, opening folders, and context-menu checks. WACK reported overall PASS; its optional blocked-executable flag remains documented in the certification notes. The [GitHub 1.0 release](https://github.com/gokcol/Tapp/releases/tag/v1.0.0) is independent of Store publication. This package has not yet been submitted to Partner Center. The last verified Store submission state is recorded below.

## Last verified submission status — 7 December 2026

Submission 2 (`1152921505702619552`) was submitted on 7 December 2026 with Tapp Find 0.1.4 (MSIX 1.0.4.0) and is **In certification**, with pre-processing underway. The previous submission is published in Microsoft Store and remains available during review. All required sections are complete. Existing free, public, worldwide availability and Everyone / 3+ ratings are retained, with automatic publication after certification. The listing includes updated release notes and two screenshots captured from the installed Windows package.

- [Partner Center submission](https://partner.microsoft.com/en-us/dashboard/products/9P6GJDKZ9FDM/overview)
- [Public Store listing, available after publishing](https://apps.microsoft.com/detail/9P6GJDKZ9FDM)
- [GitHub 0.1.4 release](https://github.com/gokcol/Tapp/releases/tag/v0.1.4)
- Verified release commit: `34cac5ac7436bfac747fd4b7a8993a7950a24e99`
- [Windows and Linux verification](https://github.com/gokcol/Tapp/actions/runs/47740601901)

The packaged-app tests passed installation, activation, metadata search, common-language rule interpretation, Unicode filenames, CSV formula escaping, and uninstall. Windows Search was unavailable on the hosted runner; the test verified graceful completion with that warning, not indexed-result coverage. WACK reported an overall PASS, with an optional blocked-executable scan flag for process-launch references. The PowerShell index query and full-trust desktop operations are explained in the certification notes and capability justification. Microsoft's final certification remains pending.

## Listing copy

**Store keywords:** `file search`, `file finder`, `metadata`, `calico cat`.

The 22 November review flagged only the `Windows Search` keyword under policy 10.1.3 (Search Terms), because it names another publisher's product. That keyword was removed and the listing resubmitted on 23 November. The package was unchanged. Do not reintroduce third-party product titles as Store keywords.

**Short description:** Find files by name, type, size, and date with flexible rules and local search.

**Description:**

Tapp Find helps you track down files with a curious calico cat at your side.

Choose folders, describe a common search in plain language, review the interpreted rules, and search. Filter by file name, path, extension, kind, size, and creation, modification, or access date. Combine rules with ALL or ANY and use wildcards or regular expressions.

On Windows, use Windows Search indexes for quick candidates or scan your selected folders directly. Hybrid mode combines both. Results appear as they are found. Inspect file metadata, reveal a match in File Explorer, save searches locally, and export results as CSV.

Common search phrases are supported in English, German, French, Spanish, and Turkish. Additional language packs can be imported. The interface is in English.

Your files and searches stay on your device. No account, advertising, analytics, or subscription is required.

Version 1.0 adds favorite folders, recent folders, compact rows, result filtering, and file actions. "File & Content Search" is our product subtitle; searching inside documents is planned and is not available yet. Current searches use file names and metadata. Natural-language support covers common patterns, not arbitrary sentences. Results are capped at 50,000 and index-only coverage may be incomplete.

## Certification notes

The app is a full-trust Tauri desktop utility. It reads file-system metadata in user-selected locations and invokes the built-in PowerShell Windows Search provider in indexed modes. It does not elevate privileges or bypass Windows permissions. Use Thorough mode to test without relying on index coverage. No sign-in or test account is needed.

Search a folder containing sample files, enter a name fragment, and click Search. Use Rules to add extension, size, and date criteria. Select a result to view metadata; double-click to reveal it in File Explorer. Content search is not implemented and is not advertised as currently available.

## Packaging

The Windows CI job builds real-identity and disposable test-identity MSIX packages, validates the manifest and executable round trip, and tests the packaged app on the disposable runner. Only the real-identity unsigned package is suitable for submission. Check test reports and screenshots before submission.

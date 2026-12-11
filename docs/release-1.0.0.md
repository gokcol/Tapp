# Tapp Find 1.0

**File & Content Search**

Tapp Find 1.0 adds a polished folder workspace and everyday result actions, with the searching calico cat icon and existing app identities preserved.

- Choose one or several start folders and restore the selection on the next launch.
- Keep up to 10 favorite folders; select one favorite or search all favorites together.
- Return to the 10 most recent folders, or clear the history.
- Open results in their default application, reveal them in Finder / Explorer / the Linux file manager, and copy names or paths.
- Use a result’s folder as the next search location, favorite it, or remove an item from the displayed results without changing the file.
- Right-click for file actions; use arrow keys to select results, Enter to open, and Shift+F10 for actions.
- Filter results instantly, switch between comfortable and compact rows, and show or hide file details.
- Updated light/dark styling and clearer folder controls. Existing rules, language packs, native indexes, scanning, and CSV export remain available.
- Correct index-only status reporting after switching search modes.

## Scope

This release searches filenames and metadata. Document-content search is still planned. It covers common Find Any File workflows but does not implement its full feature set: previews, Open With, rename/delete, Finder tags, nested Boolean groups, and native drag-out remain future work. Double-click continues to reveal a result; the Open action and Enter open it.

Searches respect OS permissions and native-index coverage. Missing or disconnected folders are reported when starting a search. Results are capped at 50,000. Windows hidden/system attribute filtering is not implemented. Natural-language parsing supports common patterns rather than arbitrary sentences.

## Packaging

App version: **1.0.0**. Microsoft Store package version: **1.1.0.0**, advancing beyond 1.0.4.0 while retaining the installed app’s identity and data.

## Validation

27 JavaScript tests cover parsing, folder persistence, the ten-favorite limit, recent-folder history, Unix/Windows paths, result actions, filtering, density, keyboard behavior, and existing search interactions. Six Rust tests cover search behavior and validation of paths opened in the default application. Windows and Linux builds passed [GitHub Actions](https://github.com/gokcol/Tapp/actions/runs/48769373031) at commit `9fba3ab`. The installed Windows package passed activation, metadata search, favorites, recent folders, filtering, density, opening folders, and context-menu checks. WACK reported an overall PASS with the existing optional process-launch flag. Windows index coverage was unavailable on the hosted runner; graceful completion was verified. The Mac application is Developer ID signed, notarized, stapled, installed, and passed native folder-picker, favorites/persistence, search, Open, clipboard, context-menu, and compact-row checks.


## Downloads

- macOS Apple Silicon: signed and notarized application ZIP.
- Windows x64: NSIS installer; Microsoft Store packaging is separate.
- Linux x64: AppImage and Debian package.
- SHA256SUMS.txt: checksums for all four downloads.

Microsoft Store submission 3, package 1.1.0.0, was submitted on 11 December 2026 and is in certification. It will publish automatically after approval; the previous Store version remains available during review.

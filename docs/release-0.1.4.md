# Tapp Find 0.1.4

**File & Content Search**

This maintenance release splits the interface into smaller components while preserving the existing search workflows and correcting interaction regressions caught during review.

- Editing or clearing query text updates the search criteria correctly.
- Import and select custom language packs, including packs saved in earlier sessions. Malformed regular expressions are rejected before saving a pack.
- Open and close Rules before entering a query, and keep manual filters when collapsing the editor.
- Date filters retain local time, including daylight-saving offsets; clearing a date no longer leaves an invalid value.
- File details appear beside results. Double-click reveals a match in Finder or File Explorer.
- Cmd/Ctrl+F and the sidebar search action focus the query input. New searches reset the results scroll position.
- Clipboard, reveal, and cancellation errors are reported in the status area.

The calico cat icon, subtitle, app identities, and saved-search storage are unchanged. Content search is still planned; this version searches filenames and metadata. Language-pack regex validation checks syntax and supported constructs, not execution-time safety for arbitrary patterns.

## Downloads

- macOS Apple Silicon: Developer ID signed, notarized, and stapled application ZIP.
- Windows x64: NSIS installer built by GitHub Actions.
- Linux x64: AppImage and Debian package built by GitHub Actions.
- SHA256SUMS.txt contains package checksums.

## Validation

17 JavaScript tests cover parsing and React interactions, including language-pack persistence, local dates, search criteria, keyboard focus, result details, and scroll reset. Five Rust tests cover the search engine. Windows and Linux builds passed [GitHub Actions](https://github.com/gokcol/Tapp/actions/runs/47740601901). The Windows MSIX passed installation, activation, metadata search, language interpretation, Unicode filenames, CSV checks, and uninstall. WACK reported an overall PASS with the documented optional process-launch flag. Windows index coverage could not be exercised on the hosted runner. Apple accepted Mac notarization, and the installed Mac app passed a native folder-search and details-panel smoke test.

## Microsoft Store

Microsoft Store update 2, package version 1.0.4.0, was submitted on 7 December 2026 and is in certification. It will publish automatically after approval. The previous version remains available while Microsoft reviews this update; GitHub downloads are available independently.

## Known limitations

Content search, previews, nested Boolean groups, Finder tags, and Windows hidden/system attribute filters are not implemented. Searches respect OS permissions, index coverage may be incomplete, and results are capped at 50,000. Natural-language parsing supports common patterns, not arbitrary sentences.

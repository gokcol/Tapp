# Architecture

The React interface sends typed query objects through Tauri IPC. A Rust worker manages each search, with cancellation flags and bounded batches emitted to the window. A job identifier prevents old searches from overwriting new results. A 50,000-result cap bounds retained hits. The UI virtualizes rows.

Native providers enumerate indexed candidates through Spotlight's `mdfind` on Mac and Windows Search OLE DB through PowerShell on Windows. The Windows adapter explicitly emits UTF-8. Index workers are cancelled or killed after 30 seconds; Hybrid then scans the chosen scope. All candidates pass the same filesystem metadata matcher. The scanner does not follow symlinks and supports search depth and dot-file/package exclusions.

The location picker requests fresh mount information on a worker when it opens. It uses Foundation on macOS, Win32 drive and storage APIs on Windows, and mountinfo and sysfs on Linux. Each selection resolves to a list of paths.

Natural-language packs map a small vocabulary to the same query rules. Custom filters store editable rules and scan options without binding them to a folder. Saved searches keep the folders, parser input, language and mode too. The client resolves rolling dates at search time. Rust validates the request and compiles a single matcher shared by index and filesystem candidates.

The scanner tracks a stack of open directories when folder totals are enabled. Each file contributes its size before matching. Each directory contributes its total to its parent once when the scanner leaves it. This requires a Thorough scan. A result limit stops the active provider and prevents starting additional roots.

## Release

Build and test on the target OS. GitHub Actions uploads Windows and Linux packages as run artifacts. For macOS, build with `npm run tauri build -- --bundles app`, then run `scripts/notarize-macos.sh` with `MYFIND_SIGN_IDENTITY` and `MYFIND_NOTARY_PROFILE`. The script checks Apple acceptance, staples the app, assesses Gatekeeper, and creates the distributable ZIP. Publish only after the same source revision passes all jobs. Keep signing keys and notarization credentials out of the repository and CI artifacts.

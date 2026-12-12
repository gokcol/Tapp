# Architecture

The React interface sends typed query objects through Tauri IPC. Folder checks and rule compilation run on a background worker. A job identifier prevents old searches from overwriting new results. A 50,000-result cap bounds retained hits. The UI virtualizes rows.

Native providers enumerate indexed candidates through Spotlight's `mdfind` on Mac and Windows Search OLE DB through PowerShell on Windows. The Windows adapter explicitly emits UTF-8. Index workers are cancelled or killed after 30 seconds; Hybrid then scans the chosen scope. All candidates pass the same filesystem metadata matcher. The scanner does not follow symlinks and supports search depth and dot-file/package exclusions.

The location picker requests fresh mount information on a worker when it opens. It uses Foundation on macOS, Win32 drive and storage APIs on Windows, and mountinfo and sysfs on Linux. Each selection resolves to a list of paths.

Natural-language packs map a small vocabulary to the same query rules. Custom filters store editable rules and scan options without binding them to a folder. Saved searches keep the folders, parser input, language and mode too. The client resolves rolling dates at search time. Rust validates the request and compiles a single matcher shared by index and filesystem candidates.

The scanner tracks a stack of open directories when folder totals are enabled. Each file contributes its size before matching. Each directory contributes its total to its parent once when the scanner leaves it. This requires a Thorough scan. A result limit stops the active provider and prevents starting additional roots.

## Performance

- The matcher evaluates filename and path conditions before requesting metadata when they can safely rule out a file. Mixed **any** queries still check metadata. Directories remain eligible for traversal even when their names fail a rule. Full result rows are allocated only for matches.
- The native index reader groups complete NUL-delimited paths into blocks. A bounded cache stores visibility decisions for ancestor folders. The scanner keeps a set of previously returned paths for indexed results, overlapping roots and ambiguous Unicode display paths.
- Rust sends up to 100 matches in the first batch and 512 thereafter, with progress updates during slower scans. The UI publishes the first matches immediately, then combines bursts over 100 ms. It sorts each new group, merges it into the visible order and flushes pending rows on completion or cancellation.
- Filtering can narrow the current matches without caching lowercase copies of every path. Export uses discovery order and a buffered writer on a background worker.

### Repeating the measurements

Run from the repository root with dependencies installed. Both benchmarks use synthetic data.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_search -- --ignored --nocapture
node --expose-gc scripts/benchmark-results.mjs
```

The Rust benchmark creates 50,000 temporary files in 200 folders, checks result counts and reports the median of five Thorough searches per case. It includes event serialization and excludes fixture creation, native indexes and the webview. The React benchmark sends 500 batches of 100 shuffled results over four seconds in jsdom. It verifies sorted samples and all exported paths. Heap growth is sampled during the run. Native rendering, disk I/O and IPC are excluded from the React measurement. Compare revisions on the same machine with the same filesystem, toolchain and settings.

## Release

Build and test on the target OS. GitHub Actions uploads Windows and Linux packages as run artifacts. For macOS, build with `npm run tauri build -- --bundles app`, then run `scripts/notarize-macos.sh` with `MYFIND_SIGN_IDENTITY` and `MYFIND_NOTARY_PROFILE`. The script checks Apple acceptance, staples the app, assesses Gatekeeper, and creates the distributable ZIP. Publish only after the same source revision passes all jobs. Keep signing keys and notarization credentials out of the repository and CI artifacts.

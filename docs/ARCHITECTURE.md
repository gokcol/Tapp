# Architecture

The React interface sends typed query objects through Tauri IPC. Folder checks and rule compilation run on a background worker. A job identifier prevents old searches from overwriting new results. A 50,000-result cap bounds retained hits. The UI virtualizes rows.

Native providers enumerate indexed candidates through Spotlight's `mdfind` on Mac and Windows Search through WinRT on Windows. Each Windows worker initializes its own apartment and requests up to 256 items at a time from a folder-scoped query. A 30-second deadline bounds index queries. Hybrid retains direct scanning when an index is unavailable. All candidates pass the same filesystem metadata matcher. The scanner does not follow symlinks and supports search depth and dot-file/package exclusions.

The location picker requests fresh mount information on a worker when it opens. It uses Foundation on macOS, Win32 drive and storage APIs on Windows, and mountinfo and sysfs on Linux. Each selection resolves to a list of paths.

Natural-language packs map a small vocabulary to the same query rules. Custom filters store editable rules and scan options without binding them to a folder. Saved searches keep the folders, parser input, language and mode too. The client resolves rolling dates at search time. Rust validates the request and compiles a single matcher shared by index and filesystem candidates.

The scanner tracks a stack of open directories when folder totals are enabled. Each file contributes its size before matching. Each directory contributes its total to its parent once when the scanner leaves it. This requires a Thorough scan. A result limit stops the active provider and prevents starting additional roots.

## Local snapshots

The optional Local provider shares the document database and its page budget. Each root has a generation, an entry count and a ready flag. A sweep updates path records in batches of at most 512, removes stale generations, then publishes the root. A stopped sweep leaves that root unavailable until refresh. File notifications update individual records. Directory changes and queue overflow trigger a new sweep. A single worker can pause between entries, releasing its transaction while waiting. Idle scheduling uses interaction timestamps from the app window only.

Local searches require every selected root to be ready. Case folding, match logic and operator support determine which predicates are safe to pass to SQLite. A contentless FTS5 trigram table narrows eligible filename searches. A second table selects document candidates for literal text. Required semantic queries can start from cached documents. SQLite returns up to 256 candidate paths at a time, releasing the read lock before the ordinary matcher checks paths, visibility, metadata and text. A cancellation handler also interrupts long SQL work. Local never falls back to a full filesystem walk.

A live preview runs only after a user edit and a configurable delay. It uses Local with a limit of at most 100 results. The client ignores messages for superseded job IDs. A backend mutex prevents overlapping previews from allocating simultaneous search pools or models. Enter uses the normal search mode and limit.

## Document index and search by meaning

The opt-in SQLite FTS5 index reuses extracted text by file identity, metadata and OCR language. Filesystem checks still control which documents appear in a search. One maintenance worker registers native folder notifications before sweeping the selected roots. A bounded event queue coalesces changes over 600 ms. Overflow requests a full refresh. The worker runs only while the app is open, skips OCR and never modifies originals.

The optional multilingual pack uses a unigram tokenizer and 256-dimensional quantized Model2Vec vectors. A meaning query loads the token table and common rows, reads less frequent rows on demand and scores document passages by cosine similarity. The index can cache these passage vectors. A database trigger invalidates them when the corresponding document is removed or replaced. The client sorts returned matches by similarity. Exact text queries do not load the model.

## Performance

- The matcher evaluates filename and path conditions before requesting metadata when they can safely rule out a file. Mixed **any** queries still check metadata. Directories remain eligible for traversal even when their names fail a rule. Full result rows are allocated only for matches.
- The Spotlight reader groups complete NUL-delimited paths into blocks. A bounded cache stores visibility decisions for ancestor folders. The scanner keeps a set of previously returned paths for indexed results, overlapping roots and ambiguous Unicode display paths.
- Rust sends up to 100 matches in the first batch and 512 thereafter, with progress updates during slower scans. The UI publishes the first matches immediately, then combines bursts over 100 ms. It sorts each new group, merges it into the visible order and flushes pending rows on completion or cancellation.
- Filtering can narrow the current matches without caching lowercase copies of every path. Export uses discovery order and a buffered writer on a background worker.

### Repeating the measurements

Run from the repository root with dependencies installed. The benchmarks use synthetic data. The million-file run needs space for one million real temporary files and a database.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_search -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_catalog -- --ignored --nocapture
TAPP_BENCH_FILES=1000000 cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_catalog -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_local_index -- --ignored --nocapture
node --expose-gc scripts/benchmark-results.mjs
```

`benchmark_catalog` creates 1,000 empty files per folder, builds the snapshot with a 2 GiB budget and checks counts for four queries. It reports build duration, database size and the median of five release-mode searches. For peak resident memory on macOS, run `/usr/bin/time -l` on the compiled test executable with `benchmark_catalog --ignored --nocapture` to exclude the compiler. `benchmark_local_index` compares four paths through the same 300 synthetic PDFs.

`benchmark_search` creates 50,000 temporary files in 200 folders, checks result counts and reports the median of five Thorough searches per case. It includes event serialization and excludes fixture creation, native indexes and the webview. The React benchmark sends 500 batches of 100 shuffled results over four seconds in jsdom. It verifies sorted samples and all exported paths. Heap growth is sampled during the run. Native rendering, disk I/O and IPC are excluded from the React measurement. Compare revisions on the same machine with the same filesystem, toolchain and settings.

## Release

Build and test on the target OS. GitHub Actions uploads Windows and Linux packages as run artifacts. For macOS, build with `npm run tauri build -- --bundles app`, then run `scripts/notarize-macos.sh` with `MYFIND_SIGN_IDENTITY` and `MYFIND_NOTARY_PROFILE`. The script checks Apple acceptance, staples the app, assesses Gatekeeper, and creates the distributable ZIP. Publish only after the same source revision passes all jobs. Keep signing keys and notarization credentials out of the repository and CI artifacts.

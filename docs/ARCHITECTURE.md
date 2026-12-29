# Architecture

The React interface sends typed query objects through Tauri IPC. Folder checks and rule compilation run on a background worker. A job identifier prevents old searches from overwriting new results. A 50,000-result cap bounds retained hits. The UI virtualizes rows. Each search owns an ordered Tauri channel. Large batches travel through the data channel without embedding every row in a new script. The receiver rejects stale jobs and keeps the original batches for CSV export and stable sort ties.

Native providers enumerate indexed candidates through Spotlight's `mdfind` on Mac and Windows Search through WinRT on Windows. Each Windows worker initializes its own apartment and requests up to 256 items at a time from a folder-scoped query. A 30-second deadline bounds index queries. Hybrid filename searches start the walk without waiting for the OS. One optional provider can supply up to 128 early path candidates. The walk remembers at most 8,192 fingerprints while checking for late hints. A collision only suppresses a hint. Every candidate still passes ordinary scope and metadata checks. The walk remains available if the provider is absent, slow or busy. All candidates pass the same filesystem metadata matcher. The scanner does not follow symlinks and supports search depth and dot-file/package exclusions.

The location picker requests fresh mount information on a worker when it opens. It uses Foundation on macOS, Win32 drive and storage APIs on Windows, and mountinfo and sysfs on Linux. Each selection resolves to a list of paths.

Natural-language packs map a small vocabulary to the same query rules. Custom filters store editable rules and scan options without binding them to a folder. Saved searches keep the folders, parser input, language and mode too. The client resolves rolling dates at search time. Rust validates the request and compiles a single matcher shared by index and filesystem candidates.

The client captures the submitted folders, text, manual rules and options at search start. Only completed full searches enter the session history. A ten-entry navigation trail and a list of ten distinct recent searches share references to those inputs. Starting a new search after going back replaces the forward branch, while recent searches keep earlier choices within the limit. Replaying restores the draft and runs a fresh query with current index, OCR and performance settings. History holds no result rows. Live previews, refinements, related-document searches and Explore stay outside it.

The scanner tracks a stack of open directories when folder totals are enabled. Each file contributes its size before matching. Each directory contributes its total to its parent once when the scanner leaves it. This requires a Thorough scan. For unranked queries a result limit stops the active provider and prevents starting additional roots.

## Local snapshots

The optional Local provider shares the document database and its page budget. Each root has a generation, an entry count and a ready flag. A full refresh records the root in `pending_refresh`, updates path records in batches of at most 512, removes stale generations and publishes the filename snapshot before processing documents. The marker tracks interruptions even after filenames become searchable. At launch, the app retries unfinished refreshes for folders still enabled, including manual ones. It rechecks metadata and reuses previously committed text for unchanged documents.

Before emitting results, Local checks every selected root with a read-only connection. It retries transient lock and I/O failures up to twice with short delays, checking cancellation between attempts. Missing snapshots and temporary access failures have separate messages. A live preview never starts a filesystem scan to recover.

The workspace requests a brief index status that skips counting cached documents. While visible, it polls every 1.5 seconds during updates and every 30 seconds while watching for changes. An idle manual index needs no polling. Clicking the status opens the detailed view.

Local searches require every selected root to be ready. Case folding, match logic and operator support determine which predicates are safe to pass to SQLite. A contentless FTS5 trigram table narrows eligible filename searches. A second table selects document candidates for literal text. Where safe, the query intersects trigrams from several required terms and unions complete alternatives. Unsupported cases retain ordinary matching. Broad metadata queries can switch to a row ID seek after a full page. Lock retries check cancellation between short waits. Required semantic queries can start from cached documents. SQLite returns up to 256 candidate paths at a time, releasing the read lock before the ordinary matcher checks paths, visibility, metadata and text. A cancellation handler also interrupts long SQL work. Local never falls back to a full filesystem walk.

A live preview runs only after a user edit and a configurable delay. It uses Local with a limit of at most 100 results. The client ignores messages for superseded job IDs. A backend mutex prevents overlapping previews from allocating simultaneous search pools or models. Enter uses the normal search mode and limit.

### Document indexing when storage is limited

A full sweep commits the filename catalog for each selected root first. A second pass streams paths in batches from the SQLite extension index. The reader checks current paths and file identity again, skips unchanged documents and commits text in batches of up to 64 documents or around 1 MiB. A single larger document is handled separately. A lower maximum page count for document writes reserves up to 4 MiB for metadata changes. If a text insert fills the database, the worker rolls back pending text and keeps the completed catalog available to searches and the file watcher. A metadata write can still fail if the filename catalog itself exceeds the budget.

## Advanced document search

The expression parser compiles folded terms once. Boolean branches contribute matching spans only when satisfied. Proximity matching advances word and phrase iterators in each direction without storing a complete list of occurrences. A heap merges successful branches in document order. Negative tests cannot rely on missing text in partially decoded documents.

ZIP documents share one bounded text buffer with byte ranges and locations for each member. Matching and meaning queries evaluate members separately. A result row carries a match count and at most one original-text excerpt. After search completion, the active Matches panel waits for a stable selection for 100 ms before expanding a multi-match file. It requests groups of five through `match_page` and retains only the inspected group. The backend checks size, modification time and visibility. The client checks match and page counts before accepting the response. The same request can build a page-to-match map without growing the result list.

A separate search within results submits the visible paths only. The backend rechecks scope, ancestor visibility and file metadata and never recursively expands folder hits. The frontend retains a single view to support Back.

## Document index and search by meaning

The opt-in SQLite FTS5 index reuses extracted text by file identity, metadata and OCR language. Filesystem checks still control which documents appear in a search. One maintenance worker registers native folder notifications before sweeping the selected roots. A bounded event queue coalesces changes over 600 ms. The worker runs only while the app is open, skips OCR and never modifies originals.

The worker merges nested notifications and handles removals before additions. An ordinary directory change updates just the affected subtree, applying the same depth, visibility and exclusion checks as a full walk. A new generation marks current entries. Path ranges with separator boundaries let SQLite return descendants in batches of 256 for stale-entry removal and text updates. Queue overflow, ambiguous renames, changes to a watched root and explicit rescan requests trigger a full refresh.

## Topic ranking and document comparison

The Smart parser extracts explicit file, size and date constraints. The remaining topic becomes a content rule. It preserves quoted topic text and uses the same relative date templates as saved filters. The keyword scorer tracks up to 32 significant query tokens over a 32-word, 240-byte sliding window with offsets into the original UTF-8. A local dictionary joins equivalents and compounds in five languages. Exact normalized phrases rank first. Additional semantic evidence increases a lexical score without pushing it above one. Live Smart previews skip embedding.

The optional Compact and Precision packs have the same pinned Model2Vec vocabulary and 256-dimensional vector space. Both use a 16 MiB vocabulary plus a 4 KiB header. A cache setting above 2 MiB also loads 8.125 MiB of frequent vectors. Other rows use positional reads. Balanced drops the model at the end of a query. With four readers, continuous indexing and at least 8 MiB per connection, a single model may remain available for 30 seconds after its last lookup. Reuse checks path, format and file stamp. A short-lived thread releases the spare reference on expiry or memory pressure. Compact stores scaled int8 weights. Precision retains float32 weights and reranks up to four shortlisted passages from their original text. Both first score cached int8 passage vectors by cosine similarity. A database trigger invalidates vectors when a document is removed or replaced. Exact text queries do not load a model.

Find related documents validates source scope, visibility, file size and modification time. It samples up to 16 sections for a topic vector and retains the lowest 384 hashes for each of two sets, words and consecutive triples. The intersection and union are compared below the shared sampling cutoff. Similar wording also needs comparable document lengths. Candidate sets are discarded after each comparison. No permanent document fingerprints or pairwise comparison table are created.

For a smaller explicit ranked result limit, a bounded heap keeps the strongest K rows. The engine publishes up to eight borrowed provisional winners on the first hit and at most every 400 ms while the heap changes. These previews remain separate from the final sorted batches sent on completion or cancellation. Live previews and the default 50,000-result safety ceiling keep streaming. The UI holds just one previous list for Back.

## Exploring selected results

The Explore dialog reuses references to visible file rows and renders 50 choices per page. The native command receives the original search scope, current resource policy, operation, optional question and selected paths with sizes and modification times. It shares the foreground job gate and cancellation token protocol with search. The worker clears search rules, checks scope, ancestor visibility and identity, and opens regular files with the same safeguards as search. No recursive scan is needed.

The document reader reuses current, permitted cache entries. Local mode reports missing text. Other modes can decode directly without indexing new documents. Passages are borrowed UTF-8 slices of at most 4 KiB. They respect page, cell, line and ZIP boundaries. Citations map byte ranges back to the same locations used by previews. A sparse newline table costs at most about 16 KiB per document on 64-bit systems. The webview gets excerpts and indices into the explicit selection.

- Summary retains a bounded set of candidate sentences and rewards term coverage and diversity. Date, institution and keyword recognition is heuristic. Ask ranks source passages by word coverage and question type, requiring explicit IDs and supporting evidence in the quoted text. These operations retain one decoded file at a time and use no embedding or generation model.
- Compare keeps two decoded files. It aligns sentences in reading order using up to 2,048 sentences of lookahead per side. Large unmatched regions can be paired approximately. It counts all changes but sends at most 80 excerpt pairs. The frontend highlights changed words within these short pairs.
- Duplicates eliminates unique sizes from byte checks and streams full SHA-256 digests through a reusable 128 KiB buffer. Similar-text checks retain at most 256 sampled word triples per document. Short texts use bounded word edit distance. Each pair in a similarity group must qualify. The displayed estimate is the weakest pair in the group. A byte-identical set supplies at most one representative for similarity. Fingerprints are discarded after each operation.

## Performance

Eco, Balanced and Performance select 1, 2 and 4 foreground readers respectively, with SQLite cache targets of 2, 4 and 8 MiB per connection. Their live delays are 800, 400 and 200 ms when previews are enabled. The presets preserve the disk budget, exclusions and disabled previews.

The background worker releases its transaction before waiting. Balanced yields while searches, match requests or Explore are active. Eco also waits for five seconds without keyboard, pointer or scroll activity in the app. Performance allows concurrent indexing. All schedules honor manual pause and high system memory pressure. The worker samples pressure on demand, reusing a sample for two seconds. It checks the kernel pressure level on macOS, physical memory load on Windows and available memory on Linux.

Optional search statistics sample the native process's resident memory once per second during visible full searches and again at completion using Mach task information, the Windows working set or Linux `VmRSS`. This point sample excludes separate webview processes. Peak memory measurements require a separate benchmark.

- The matcher evaluates filename and path conditions before requesting metadata when they can safely rule out a file. Mixed **any** queries still check metadata. Directories remain eligible for traversal even when their names fail a rule. Full result rows are allocated only for matches.
- The Spotlight reader groups complete NUL-delimited paths into blocks. A bounded cache stores visibility decisions for ancestor folders. The scanner keeps a set of previously returned paths for indexed results, overlapping roots and ambiguous Unicode display paths.
- Rust sends one first result immediately and up to 512 per batch thereafter, with progress updates during slower scans. The UI publishes the first group immediately, then combines bursts over 100, 200 or 320 ms as the list grows. It sorts each new group, merges it into the visible order and flushes pending rows on completion or cancellation.
- Filtering can narrow the current matches without caching lowercase copies of every path. Export uses discovery order and a buffered writer on a background worker.

Large plain-text files (at least 256 KiB) with a single literal or exclusion rule can use a 64 KiB streaming window. It keeps context before and after a hit and revalidates incomplete UTF-8 characters in the next block. Excessive whitespace, normalization that could change offsets and UTF-16 use the ordinary reader on the same handle. Cacheable misses need complete text for storage. The full reader reuses its UTF-8 input allocation. Parallel document workers are created on demand and released under memory pressure. No index migration is necessary.

### Repeating the measurements

See [the v2.2 comparison](benchmarks-2.2.0.md) for the desktop process sampler, large document and slow provider fixtures.

Run from the repository root with dependencies installed. The benchmarks use synthetic data. The million-file run needs space for one million real temporary files and a database.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_discovery -- --ignored --nocapture --test-threads=1
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_search -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_catalog -- --ignored --nocapture
TAPP_BENCH_FILES=1000000 cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_catalog -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_local_index -- --ignored --nocapture
TAPP_MODEL=/absolute/path/compact.tappmodel TAPP_PRECISION_MODEL=/absolute/path/precision.tappmodel cargo test --manifest-path src-tauri/Cargo.toml --locked --release benchmark_smart -- --ignored --nocapture
node --expose-gc scripts/benchmark-results.mjs
```

`benchmark_catalog` creates 1,000 empty files per folder, builds the snapshot with a 2 GiB budget and checks counts for four queries. It reports build duration, database size and the median of five release-mode searches. For peak resident memory on macOS, run `/usr/bin/time -l` on the compiled test executable with `benchmark_catalog --ignored --nocapture` to exclude the compiler. `benchmark_local_index` compares direct scanning, cache creation, repeated scans, indexed phrases and indexed expressions on the same 300 synthetic PDFs.

`benchmark_search` creates 50,000 temporary files in 200 folders, checks result counts and reports the median of five Thorough searches per case. It includes event serialization and excludes fixture creation, native indexes and the webview. The discovery benchmark creates 256 synthetic text files in 128 duplicate pairs, each about 8 KiB. It measures the median of five runs after one warm-up, including file reads and request and response conversion. On macOS, run the compiled test executable under time -l with benchmark_discovery --ignored --nocapture --test-threads=1 for peak resident memory. The React benchmark sends 500 batches of 100 shuffled results over four seconds in jsdom. It verifies sorted samples and all exported paths. Heap growth is sampled during the run. Native rendering, disk I/O and IPC are excluded from the React measurement. Compare revisions on the same machine with the same filesystem, toolchain and settings.

## Release

Build and test on the target OS. GitHub Actions uploads Windows and Linux packages as run artifacts. For macOS, build with `npm run tauri build -- --bundles app`, then run `scripts/notarize-macos.sh` with `MYFIND_SIGN_IDENTITY` and `MYFIND_NOTARY_PROFILE`. The script checks Apple acceptance, staples the app, assesses Gatekeeper, and creates the distributable ZIP. Publish only after the same source revision passes all jobs. Keep signing keys and notarization credentials out of the repository and CI artifacts.

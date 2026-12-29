# Tapp Find 2.2 performance checks

Compared with v2.1.0 (`d61fb33`) on the same Apple silicon Mac using release builds and generated data. No personal files, existing indexes or search history were used. These results describe this workload. OS caches, WebKit memory reclamation, other processes and hardware can change them.

## Desktop window

Three fresh launches of each version ran 100 consecutive Thorough searches over 1,000 real text files and their folder, with a half-second pause at checkpoints. Each search had to show a result row and return 1,001 entries. The isolated test build uses the real Tauri command, React view, IPC and WebKit. Times measure the first animation frame callback after the results render. This is a proxy for first display and excludes application launch.

| Median across three runs | 2.1.0 | 2.2.0 |
| --- | ---: | ---: |
| First search, first frame | 59 ms | 52 ms |
| Repeated searches, first frame | 15 ms | 15 ms |
| Resident memory after 10 searches | 246.9 MiB | 238.0 MiB |
| After 50 searches | 367.4 MiB | 327.0 MiB |
| After 100 searches | 502.3 MiB | 346.3 MiB |
| Sampled peak | 502.3 MiB | 346.3 MiB |

The sampler adds process RSS for the app and new WebKit WebContent, GPU and networking processes that exit with it. It samples at roughly 80 ms plus process enumeration time. Shared pages can be counted twice and brief peaks missed. The 100-search readings ranged from 444 to 505 MiB and 340 to 420 MiB respectively. Memory still rose over the run. This test cannot establish a permanent memory leak or a fixed memory ceiling.

## Engine

| Synthetic workload | 2.1.0 | 2.2.0 |
| --- | ---: | ---: |
| Delayed OS index, time to first Hybrid batch | 256.04 ms | 0.22 ms |
| Same query, time to 256 unique PDF hits among 4,096 files | 257.64 ms | 2.44 ms |
| 12,441,632-byte plain text, maximum test process RSS | 34.33 MiB | 10.34 MiB |
| Same file, first phrase search | 11.76 ms | 8.31 ms |
| Same file, repeated phrase search | 9.35 ms | 8.21 ms |
| Local phrase “international atlas”, 40 of 4,000 files | 105.91 ms | 1.77 ms |
| Same words as filename fragments | 6.02 ms | 0.76 ms |
| Single-word control “atlas” | 1.72 ms | 1.43 ms |
| SQLite selection, 20,000 matching metadata rows | 53.52 ms | 6.21 ms |
| 300 PDFs, eight pages each, direct scan | 25.55 ms | 25.18 ms |
| One 800-page PDF | 5.75 ms | 5.44 ms |
| 100 DOCX files, 501 paragraphs each | 15.27 ms | 14.81 ms |
| 800 multilingual text files | 68.87 ms | 68.58 ms |
| 300 PDFs, 30 hits, Local | 1.51 ms | 1.29 ms |
| Catalog build, 100,000 files | 1.33 s | 0.79 s |
| Catalog build, 1,000,000 files | 15.07 s | 13.94 s |
| Single filename in 1,000,000 files | 7.56 ms | 6.19 ms |
| Extension returning 1,000 files in that catalog | 6.15 ms | 6.24 ms |
| Catalog disk size, 1,000,000 files | 355 MiB | 355 MiB |

- The delayed provider deliberately returns no hints after 250 ms. This isolates the effect of waiting for it. The new worker may finish after the scan. Actual Spotlight and Windows Search times vary.
- The phrase fixture puts “international” in every document and “atlas” in only 40. Both versions verified all expected names. Version 2.2 checked 40 candidates instead of 4,000. The metadata test checks every path in order and excludes filesystem matching.
- Document and selective query times are medians of four paired runs, reversing the order on alternating runs. Repeated timings use five trials within each run. The text fixture generates its data in small blocks. Maximum RSS is from a separate invocation under `/usr/bin/time -l` without the compiler. First searches used newly written files and can benefit from the OS cache.
- Catalog builds are single runs, with five timed lookups per case. Small differences are sensitive to system load. The direct PDF, DOCX and multilingual scans were broadly similar.
- Setting the cancellation flag at a batch boundary took a median of 1.92 µs and 2.21 µs respectively to finish. This excludes keyboard handling, blocked I/O and window rendering. The UI tests separately check flushing pending rows and discarding superseded results.

## Interface replay

| Production React in jsdom, median of three fresh processes | 2.1.0 | 2.2.0 |
| --- | ---: | ---: |
| 50,000 filenames, process CPU time | 457 ms | 452 ms |
| Retained JS heap growth | 6.83 MiB | 6.55 MiB |
| Sampled peak JS heap growth | 39 MiB | 33 MiB |
| 10,000 documents, process CPU time | 110 ms | 103 ms |
| Retained JS heap growth | 13.00 MiB | 13.02 MiB |
| Sampled peak JS heap growth | 29 MiB | 29 MiB |

Replays use Node 26.15.1, 100 rows per batch, and the same dependencies and script for both versions. They check sorting and every exported path. All 10,000 document filenames, match counts and initial excerpts agreed. The file fixture and replay input are allocated before measurement. The sampled JS peak varies with garbage collection. These measurements exclude disk access, IPC and the desktop window.

## Reproduction

Run from the repository root with npm dependencies installed. Use a new directory for the replay. For the baseline, extract v2.1.0 into a separate working directory under `artifacts`. For the new Rust fixtures copy the two appended document benchmarks, the local benchmark module and the Hybrid test module into that copy, declare the test modules and include the same test-only delayed provider branch.

```sh
mkdir -p artifacts/replay-220
TAPP_BENCH_REPLAY="$PWD/artifacts/replay-220" cargo test --locked --release --manifest-path src-tauri/Cargo.toml benchmark_preview_payload -- --ignored --nocapture
cargo test --locked --release --manifest-path src-tauri/Cargo.toml -- --ignored --test-threads=1 --nocapture benchmark_large_text benchmark_docx benchmark_documents benchmark_local_index benchmark_selective_local benchmark_catalog_paging benchmark_hybrid
cargo test --locked --release --manifest-path src-tauri/Cargo.toml catalog::benchmark_catalog -- --ignored --nocapture
TAPP_BENCH_FILES=1000000 cargo test --locked --release --manifest-path src-tauri/Cargo.toml catalog::benchmark_catalog -- --ignored --nocapture
node --expose-gc scripts/benchmark-results.mjs . 8 50000
TAPP_BENCH_REPLAY=artifacts/replay-220 node --expose-gc scripts/benchmark-results.mjs . 3 10000
TAPP_BENCH_ROUNDS=3 python3 scripts/benchmark-desktop.py .
```

The desktop script builds a separate, temporary Mac test program with a private webview. Pass the other checkout as its argument for comparison. The additional commands and automatic searches exist only in that test build.

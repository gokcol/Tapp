# Tapp Find 2.1 performance checks

The baseline was tag v2.0.1 (`aae95a6`) with only the benchmark harness added. Both revisions ran on the same Apple silicon Mac using release builds, default search options and synthetic files. No personal documents were used.

| Workload | v2.0.1 | v2.1.0 |
| --- | ---: | ---: |
| 10,000 text files with five hits each, serialized events | 12.13 MiB | 4.42 MiB |
| Same documents, retained JavaScript heap growth | 28.33 MiB | 13.25 MiB |
| Same documents, sampled peak JavaScript heap growth | 44 MiB | 29 MiB |
| Same documents, UI process CPU time | 156 ms | 110 ms |
| Same documents, first rendered rows in the test DOM | 15 ms | 13 ms |
| 50,000 filenames, UI process CPU time | 660 ms | 457 ms |
| 50,000 filenames, retained JavaScript heap growth | 6.32 MiB | 6.38 MiB |
| 50,000 filenames, sampled peak JavaScript heap growth | 43 MiB | 34 MiB |
| 20-file directory move, 5,020 documents | 108.13 ms | 3.37 ms |
| Build filename index for 100,000 files | 893 ms | 902 ms |
| Local filename lookup, one match in 100,000 files | 2.63 ms | 2.54 ms |
| Local text query, 30 matching PDFs out of 300 | 1.23 ms | 1.21 ms |

The largest change came from sending just one initial passage. All 10,000 filenames, hit counts and first excerpts matched. Selecting a document can require an additional read. Filename-only retained heap was essentially unchanged. Small timing differences can reflect system load.

## Methods

- **Interface** uses production React in jsdom on Node 26.15.0, with the same dependencies and benchmark script for both revisions. Values are medians of three fresh processes. It delivers batches of 100 every 3 ms for documents and 8 ms for filenames. Elapsed time is deliberately paced. The document replay parses serialized Rust rows as they arrive. Raw inputs and filename fixtures are allocated before measuring. Retained growth uses explicit garbage collection. Sampled peaks can miss transient allocations. These tests exclude disk access, desktop IPC, webview painting and whole-app memory.
- **Directory move** uses one warm-up and five measured moves. The median excludes OS event delivery and debounce. The old full refresh checked 5,020 documents. The targeted refresh checked 20. Both preserved 5,020 indexed documents and 5,022 catalog entries after every move.
- **Engine** checks use the built-in catalog and PDF fixtures. Catalog build time is one run. Local lookups and the PDF query use median timings. The dense text scan varied across runs, so no general speedup is inferred for reading every file. In a separate five-trial cancellation check both engines stopped within 0.02 ms after setting the flag at a batch boundary. That excludes keyboard handling, stalled reads and rendering.

## Reproduction

Run from the repository root with dependencies installed. Use a new empty output directory for each replay. The replay writer refuses to overwrite existing data.

```sh
mkdir -p artifacts/bench-210
TAPP_BENCH_REPLAY="$PWD/artifacts/bench-210" cargo test --locked --release --manifest-path src-tauri/Cargo.toml benchmark_preview_payload -- --ignored --nocapture
TAPP_BENCH_REPLAY=artifacts/bench-210 node --expose-gc scripts/benchmark-results.mjs . 3 10000
node --expose-gc scripts/benchmark-results.mjs . 8 50000
cargo test --locked --release --manifest-path src-tauri/Cargo.toml -- --ignored --test-threads=1 --nocapture benchmark_directory_move benchmark_catalog benchmark_local_index
```

For v2.0.1, export the tag to a separate directory. Copy the new test modules `search/tests/preview_benchmark.rs` and `matcher/content/maintenance/benchmark.rs` under its `src-tauri/src`. Declare them inside the search tests and as a test-only maintenance submodule respectively. Set `TAPP_BENCH_FULL_REFRESH=1` for the old directory move to reproduce its full-refresh event handling. Run the v2.1 interface script with the exported project path as its first argument and the corresponding replay directory.

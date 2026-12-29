# Tapp Find 2.2.0

## Faster starts and lower memory use

- Hybrid starts scanning immediately. Spotlight and Windows Search can suggest early matches while the scan runs. With a result limit, the first matches can arrive in a different order.
- Large text, Markdown, CSV and log files can be searched in small blocks. Matches across block boundaries retain their original text and line numbers. Complex queries and encodings still use the full reader.
- Local searches can narrow a multi-word request before opening documents. Broad metadata queries avoid sorting the remaining results on every page.
- Tapp Find releases parallel readers under memory pressure and restores them when needed. Large result batches use a dedicated channel to the window.

## See progress as you search

- For Smart, Meaning and related searches with a smaller result limit, **Best matches so far** previews up to eight leading files. Wait for final rankings or press Stop to use the strongest matches found so far.
- Enable **Show search statistics** in **Index & OCR** to see elapsed time, entries checked, native process memory and the current preset during longer searches. The completed search also reports cache reuse.

## Compared with 2.1

On an Apple silicon Mac, median sampled resident memory after 100 consecutive searches fell from 502 to 346 MiB across Tapp Find and its WebKit processes. In a separate plain-text test, peak engine memory fell from 34.3 to 10.3 MiB. All 10,000 filenames, match counts and initial excerpts matched in the document replay. [See the benchmark results and limitations](https://github.com/gokcol/Tapp/blob/v2.2.0/docs/benchmarks-2.2.0.md).

Your existing indexes, storage limit, saved searches, custom filters and offline model packs remain compatible. No rebuild or model download is required. Hybrid and Thorough work without an index.

## Downloads

| Platform | File |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-2.2.0-macos-arm64.zip` · Extract the signed and notarized app and move it to Applications. |
| Windows x64 | `Tapp-Find-2.2.0-windows-x64-setup.exe` · The standalone installer is unsigned. |
| Linux x64 | `Tapp-Find-2.2.0-linux-amd64.AppImage` or `Tapp-Find-2.2.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the four downloads.

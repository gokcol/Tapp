# Tapp Find 1.6.0

**File & Content Search**

[Version 1.6.0](docs/release-1.6.0.md) opens in a smaller, full-width workspace with folder controls and saved searches in the toolbar. Turn on **Appearance → Show folder sidebar** to keep the folder list visible. You can still search by name, metadata or document text without installing a model. Formerly MyFind and Calico Sleuth.

A local desktop file finder for macOS, Windows, and Linux. Built with Rust, Tauri 2, React, and TypeScript.

## Search

1. Choose a folder or keep the current one. Type a filename such as `annual report.pdf`, or try `PDFs modified last month`. The rules appear as you type.
2. Press **Enter** to search. You can also start with a quick filter such as **Images**, add a filename, then press **Enter**.
3. Use **Add filter** to narrow the search, click a filter to edit it, or use its **×** to remove it. If the criteria change, **Update results** runs the new search. **Filter results** narrows the current list instantly.

**Rules** opens the full editor. Combine conditions with **all** or **any**. Use the controls on each row to insert or remove a condition. Select a row for help with its values.

| To find | Set this rule |
| --- | --- |
| Both `report.pdf` and `report.docx` | **Name without extension** is `report` |
| Items under a folder called Archive | **Folder names** is `Archive` |
| A phrase in that exact order | **Name** contains phrase `annual report` |
| Separate pieces in any order, including parts of words | **Name** has all fragments `ann rep` |
| Both complete words in any order | **Name** has all whole words `annual report` |
| Any of several extensions | **Extension** is any of `pdf, docx, txt` |
| Spreadsheets changed recently | **Category** is **Spreadsheet** and **Modified** in the last **2 weeks** |

Categories group files by extension. You can also match a full path, kind, size in bytes through TB, or creation and access dates. Text rules support prefixes, suffixes, exclusions, comma-separated alternatives, wildcards (`*`, `?`) and regular expressions. Turkish literal matching distinguishes dotted and dotless I when Turkish is selected. Regular expressions use the regex engine’s Unicode case rules.

Editing a rule inferred from the search text moves the criteria into explicit filters and clears the text field. Those filters stay in place when you type again. **Clear all** removes the criteria. **New search** also clears the results and keeps the selected folders.

**Saved searches → Save search** stores the folders, query, rules, language, mode and search options locally, even before the first run. Select a saved search to review or refine it, then press **Enter**. Searches saved in 1.0 still open with their original rules.

### Search document text

1. Pick a folder. Open the **Name** menu in the search box and choose **Content** or **Name + Content**.
2. Type a phrase such as `annual budget` without surrounding quotes. Content scopes treat words like "PDF" and "last month" as text. Spaces in a phrase can match tabs and line breaks. Use **Add filter** to constrain the extension or modification date.
3. Press **Enter**. Select a result to browse up to five highlighted excerpts under **Matches**, copy an excerpt, or switch to **Details** for file information. Compact rows keep excerpts in the inspector. **Filter results** narrows names and paths only.

**Name + Content** accepts a matching filename immediately. Choose **Content** to require a text match and see the excerpt. Under **Rules**, add **Text content** to combine phrases, fragments, whole words, comma-separated alternatives, exclusions or regular expressions with metadata. For example, use **Match all**, **Extension** is `pdf`, **Text content** contains phrase `annual budget` and **Text content** excludes `draft`. Use **Save as filter** to reuse the combination elsewhere.

| Files | Searched text and location |
| --- | --- |
| PDF | Extractable text by page. Reading order, font encoding and line breaks can affect results. Enable OCR for pages without extractable text. |
| DOCX | Word body paragraphs and tables, including words split across formatted runs. Headers, footers, embedded objects and legacy DOC files are outside the search. |
| TXT, MD, MARKDOWN, CSV, TSV | Source text by line, including Markdown syntax and delimiters. UTF-8 or UTF-16 with a byte order mark. |
| XLSX, XLSM, XLS, ODS | Worksheet values by sheet name and cell address. Formula results depend on saved values. Number and date formatting may differ from the spreadsheet. Repeated ODS regions show the first coordinate. |
| PPTX, PPSX, ODP | Text on slides, in presentation order. Embedded objects and speaker notes are outside the search. |
| ODT | Paragraphs, headings and tables. |
| HTML, HTM, XML | HTML text with scripts and styles skipped, or XML element text and CDATA. Markup is never executed. Locations refer to extracted text. |
| PNG, JPEG, BMP, WebP | Optional OCR with the selected recognition language. |

**Hybrid** starts a direct scan and uses Spotlight or Windows Search to prioritize up to 128 candidates for suitable content queries. Every candidate still passes the same local checks. **Thorough** skips the OS index. Content rules temporarily switch **Fast** to **Hybrid**. Linux uses direct scanning for content. Folder totals still require **Thorough**. Under **Match all**, file attributes narrow the search before documents are read.

#### Search by meaning

Download [Tapp-Find-Multilingual-v1.tappmodel](https://github.com/gokcol/Tapp/releases/download/v1.6.0/Tapp-Find-Multilingual-v1.tappmodel) once (140 MiB). Choose **Meaning → Index & OCR → Import model…** and select the file. The app checks its SHA-256 digest and stores a local copy. No network service is used during search.

Enter a short description such as `travel expenses` or `seyahat masrafları`. You can also combine **Rules → Text content → is related to** with metadata filters. Review the excerpt and its location. The percentage measures similarity. Matches are approximate and can vary by language. Results are ranked within the configured result limit. Use **Content** for exact phrases, codes and names. Enabling the local index allows later queries to reuse passage vectors.

The pack adapts [MinishLab's multilingual Model2Vec weights](https://huggingface.co/minishlab/potion-multilingual-128M/tree/73908c3438cf03b6a01bcb9611d62b23d0726f08) with [MIT attribution](docs/semantic-model-license.txt). To rebuild with Python 3.11+ and NumPy, place that revision's `tokenizer.json` and `model.safetensors` in a directory and run `python3 scripts/pack-semantic-model.py DIRECTORY Tapp-Find-Multilingual-v1.tappmodel`. The script validates both source digests.

#### Index & OCR

Click **Index & OCR** below the query field. OCR and cached text apply to content searches. Indexing, automatic updates and OCR start off.

- **Local index** remembers your selected folders. All current roots must be opted in. Searches populate and update a local SQLite FTS5 index as they read files. Each search still checks the filesystem and verifies read access, size, timestamps and OCR settings before reusing text. The default is to refresh changed files on the next search that reads them. The status bar reports how many reads were reused. If storage is unavailable, the scan continues directly.
- **Update automatically** scans visible documents in selected folders when you apply the setting and when you launch Tapp Find. It tracks changes while the app is open. Background scans skip hidden items, packages, trash, symlinks and OCR. **Pause** keeps the index and stops watching. Use the refresh button to catch up after a missed notification or a disconnected disk. Remove a folder with the trash button and confirm to delete its indexed entries. A parent folder that is still being indexed can add those documents again.
- The index stores unencrypted document text, locations, paths and passage vectors. Older entries can remain after moving or deleting a file. **Clear entire index** removes the database and resets indexing for every folder. To force fresh extraction, turn off Local index. The database has a 512 MiB budget with standard 4 KiB pages. Extracted text over 4 MiB is searched without caching.
- **Text recognition** lists installed Tesseract languages. Choose one for this session. Tesseract reads supported images and Poppler's `pdftoppm` renders PDF pages with no extracted text. Both programs run locally and are optional. On macOS and Linux the app checks `/opt/homebrew/bin`, `/usr/local/bin` and `/usr/bin`. On Windows it checks `Tesseract-OCR`, `poppler/Library/bin` and `poppler/bin` under Program Files. OCR can misread text, especially with faint scans or an incorrect language. Scans inside pages that also contain native text may be missed.
- OCR runs serially, with a maximum of 24 megapixels per image, 50 OCR pages per PDF and 25 seconds per tool invocation. If recognition stops partway through a PDF, available text can still produce positive matches. The app flags incomplete OCR and avoids caching the partial result.

Limits per document are 32 MiB of input and 16 MiB of extracted UTF-8 text. DOCX body XML and individual PDF decompression operations have a 16 MiB limit. PDF files and presentations are limited to 2,000 pages or slides. Spreadsheets are limited to 1,024 sheets and 250,000 nonempty cells. Large or unusually sparse legacy workbooks may be skipped. The status bar summarizes skipped documents. Excerpts stay out of CSV exports and saved searches. Saving a search or filter retains your query or rules locally.

### Custom filters

Build a set of rules, open **Rules → Save as filter**, and give it a name. For example, type `PDFs over 10 MB modified last month` and save it as **Large monthly PDFs**. The preview shows the rules and options that will be saved. Relative dates update each time you search.

Select it from **Add filter** or **Saved searches → Custom filters**. When rules are already present, choose **Add to rules** to combine them or **Replace rules** to start with the saved set. The filter's match mode and search options apply to the whole set. Your folders, language and preferred search mode stay the same. Review the rules and press **Enter** to search.

Edits affect only the current search. To update a filter, save it under the same name and confirm **Replace filter**. Use **×** beside its name under **Saved searches → Custom filters** to remove it.

### Search options

Open **Rules → Search options** to include hidden items, package contents or trash, match case, ignore accents, set a maximum depth or stop after 1 to 50,000 results. A depth of 1 searches the immediate contents of each selected folder. A limit stops the search at the first matches found, before you sort the list.

**Calculate folder sizes** temporarily uses **Thorough** mode. It totals accessible files inside each folder within the depth and visibility settings. Files count toward the total even if they don’t match your other rules. Without this option the directory’s own metadata supplies its size.

### Search modes

- **Hybrid** uses the native index and a folder scan. Content searches run both concurrently.
- **Fast** uses the native index only for filename and metadata searches. It may miss unindexed files.
- **Thorough** scans the filesystem on every platform.

macOS queries Spotlight using `mdfind`. Windows uses folder-scoped WinRT queries directly against Windows Search. Index queries have a 30-second timeout. Linux currently supports the scanner; Hybrid falls back with an explanatory message. Symlinks are returned but never followed. Searches respect OS access permissions. Enable Full Disk Access yourself in macOS settings if you want protected locations to be searchable.

### Folders and results

Open the location menu beside the search field. Pick a common folder, the startup disk, all internal disks, connected external drives, or **Entire computer** for all detected internal and external disks. Use **Choose folders…** for a custom selection. Drive detection depends on the operating system. The selected paths are remembered, so reselect a disk group after connecting another drive.

Use **+** beside the current location to add another folder. With multiple roots, each folder has its own chip. The star saves a favorite and **×** removes the folder from this search. Use the location menu to manage up to 10 favorites, choose **Use all favorites**, or return to one of the last 10 folders. Click a shortcut to replace the current selection, or use its **+** to add it.

The window opens at 960 × 640 and can be resized. The folder sidebar starts hidden unless you previously enabled it explicitly. Open **Appearance → Show folder sidebar** to preview it, then select **Apply**. The sidebar preference is independent of the three visual presets.

Results appear as the search runs. Select a file for details or double-click to reveal it in the file manager. Right-click or use **…** to open, reveal, copy its path or name, search or favorite its folder, or remove it from the list. Removing a result leaves the file untouched. You can hide details, switch to compact rows and export the filtered list to CSV.

| Shortcut | Action |
| --- | --- |
| Cmd/Ctrl+F | Select the search text |
| Cmd/Ctrl+, | Open Appearance |
| Down Arrow in either search field | Select the first visible result |
| Enter on a result | Open the file or folder |
| Cmd/Ctrl+Enter on a result | Reveal in the file manager |
| Cmd/Ctrl+C on a result | Copy its path |
| Shift+F10 | Show file actions |
| Escape | Dismiss a menu, clear the focused result filter or stop a running search |

## Appearance

Click the gear in the top right to preview **Classic** (the original indigo workspace), **Minimal** (compact rows and an icons-only toolbar) or **Comfortable** (larger text and the Calico accent). Each preset keeps your System, Light or Dark theme.

Choose an accent, button style and shape, toolbar labels, text size, result spacing and row dividers. **Apply** saves the settings on this computer. **Cancel** or **Escape** discards the preview. To return to Classic and the system theme, choose **Restore defaults** and **Apply**. The **Compact rows** button above the results changes the same spacing preference.

## Natural language

English, German, French, Spanish and Turkish support common phrases for PDFs, images, size, last month, the last seven days and creation or modification dates. Try `PDFs modified last month` or `Geçen ay değiştirilen PDF dosyaları`. Quote a filename fragment to combine it with filters, as in `"annual report" PDFs`. Check the displayed filters because the parser may ignore unrecognized words in a phrase. Standalone unrecognized text matches filenames literally. Size phrases use a greater-than comparison. Edit the rule for smaller-than searches.

Use **Import language pack** beside the language selector to load a local JSON file. See [the Italian example](languages/it.json). Interface labels are in English.

## Build

Install Node.js 22+, Rust stable, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm ci
npm run tauri dev
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

GitHub Actions builds Windows NSIS installers and Linux AppImages/deb packages. Mac release builds are Developer ID signed and notarized locally without exporting signing credentials.

Run `cargo test --release --manifest-path src-tauri/Cargo.toml benchmark_documents -- --ignored --nocapture` to measure first-result and total scan times. The benchmark creates temporary synthetic PDFs and multilingual text files, checks result counts and reports median timings across five runs. It excludes setup and UI rendering. Substitute `benchmark_local_index` to compare direct search, first indexing and repeated searches. Run `python3 scripts/check-document-formats.py` for the optional desktop reader and OCR checks.

## Current boundaries

Creation and access times depend on the filesystem. Hidden-item filtering checks dot-prefixed names and the native hidden flag on macOS and Windows. The app does not yet support nested Boolean groups, Finder tags or comments, Windows ACL filters or native drag-out. File deletion, renaming, Open With and Quick Look are outside this version. Windows standalone binaries are unsigned. Linux packages are built in CI.

## Contributing

Report reproducible bugs with OS, search rules, and a synthetic sample directory. Do not upload personal filenames or documents. Run the Rust and parser tests before submitting changes. New language packs should include equivalent examples and expected rules.

## License

MIT. See LICENSE.

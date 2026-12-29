# Tapp Find 2.2.3

**File & Content Search**

[Version 2.2.3](docs/release-2.2.3.md) adds offline search tutorials, a new About card and a separate update view. Press **F1** for help or open [Help and app information](#help-and-app-updates) beside the gear.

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

**Saved searches → Recent searches** keeps up to 10 distinct completed searches until you quit. Choose one or use the **Previous search** and **Next search** arrows to rerun it. Relative dates update, and results reflect the current files or local snapshot. **Clear** removes this history and leaves your saved searches and recent folders intact. For an instant return after **Search within results**, use **Back to results**.

### Explore selected files

Run a search, select a file and choose **Explore** in the results toolbar. A book icon opens the same tool in compact layouts. The list contains files from your current visible results. You can filter the list by name or path, tick additional files and switch tools without losing your selection. A filter in Explore only changes which choices you see. Check the selected count before starting.

| Tool | What it does |
| --- | --- |
| **Summary** | Pick up to 12 documents. Each summary quotes up to four passages in reading order and suggests dates, organizations and keywords with their source locations. |
| **Ask** | Ask a focused question such as “When is the Atlas payment due?” across up to 12 documents. The app ranks up to three passages per file and shows the strongest matches first. |
| **Compare** | Choose two versions. Use the arrows to swap them. Read changed text side by side and review additions and removals. Counts cover the extracted text. The first 80 differences are shown, with up to 440 characters per side. |
| **Duplicates** | Check up to 256 files for exact copies and similar wording. Turn off **Also check for similar text** to check up to 50,000 files of any format for exact copies. The app has no delete action. |

Click a source to open the original file. The location identifies the page, slide, cell, paragraph, line, chapter or archive member where available. **Copy citation** copies a passage, its full file path and its location. For a ZIP entry, opening the source opens the archive.

Ask uses the words in your question and common question forms in English, German, French, Spanish and Turkish. Use the language of the document. Answers are excerpts that you can check against the source. The app can miss paraphrases and answers spread over several sentences. Dates, organization names and keywords are suggestions. Compare looks at extracted text and can miss formatting changes. OCR quality affects every text tool.

**Local** uses cached document text. Switch to **Hybrid** and rerun your search for a file missing from the cache. Exact checks read the original bytes of same-size files even in Local mode. Similarity estimates can reach 100% for different files. Only the **Exact copies** label indicates equal sizes and SHA-256 hashes. Review any notices for skipped or incomplete documents.

### Search document text

1. Pick a folder. Open the **Name** menu in the search box and choose **Content** or **Name + Content**.
2. Type a phrase such as `annual budget` without surrounding quotes. Content scopes treat words like "PDF" and "last month" as text. Spaces in a phrase can match tabs and line breaks. Use **Add filter** to constrain the extension or modification date.
3. Press **Enter**. Each matching document starts with at most one highlighted excerpt. After the search finishes, select a result and open **Matches** to load passages for that file in groups of five. Use the arrows for individual matches or **Previous** and **Next** for groups.

In long documents, use **Show matching pages** to jump to the first match on a PDF page. Slides and chapters have corresponding controls. Copy an excerpt or switch to **Details** for file information. Compact rows keep excerpts in the inspector. **Filter results** narrows names and paths only.

**Name + Content** accepts a matching filename immediately. Choose **Content** to require a text match and see the excerpt. Under **Rules**, add **Text content** to combine phrases, fragments, whole words, comma-separated alternatives, exclusions or regular expressions with metadata. For example, use **Match all**, **Extension** is `pdf`, **Text content** contains phrase `annual budget` and **Text content** excludes `draft`. Use **Save as filter** to reuse the combination elsewhere.

| Files | Searched text and location |
| --- | --- |
| PDF | Extractable text by page. Reading order, font encoding and line breaks can affect results. Enable OCR for pages without extractable text. |
| DOCX | Word body paragraphs and tables, including words split across formatted runs. Headers, footers and embedded objects are outside the search. |
| DOC | Main body of unencrypted Word 97–2003 files. Older encodings and embedded objects may be unavailable. |
| TXT, MD, MARKDOWN, CSV, TSV, LOG, RST, JSON | Source text by line, including Markdown syntax and delimiters. UTF-8 or UTF-16 with a byte order mark. |
| XLSX, XLSM, XLS, ODS | Worksheet values by sheet name and cell address. Formula results depend on saved values. Number and date formatting may differ from the spreadsheet. Repeated ODS regions show the first coordinate. |
| PPT, PPS, PPTX, PPSX, ODP | Text on slides, in presentation order. Embedded objects and speaker notes are outside the search. |
| ODT | Paragraphs, headings and tables. |
| HTML, HTM, XML | HTML text with scripts and styles skipped, or XML element text and CDATA. Markup is never executed. Locations refer to extracted text. |
| EPUB | Chapters in the book's reading order. Encrypted content is skipped. |
| RTF | Visible text and paragraph breaks. Embedded objects are skipped. |
| EML, MSG | Message headers and the plain or HTML body. Attachments are skipped. MSG with only compressed RTF may provide just headers. |
| ZIP | Supported documents inside one archive level. The result opens the archive. Each excerpt identifies its member and position. |
| PNG, JPEG, BMP, WebP | Optional OCR with the selected recognition language. |

**Hybrid** starts a direct scan and uses Spotlight or Windows Search to prioritize up to 128 candidates for suitable content queries. Every candidate still passes the same local checks. **Thorough** skips the OS index. Content rules temporarily switch **Fast** to **Hybrid**. Linux uses direct scanning for content. Folder totals still require **Thorough**. Under **Match all**, file attributes narrow the search before documents are read.

#### Expressions and proximity

Choose **Expression** in the search box, or choose **Rules → Text content → matches expression**. Use uppercase operators and double quotes around phrases. **Content** still searches for the literal phrase, including operator words.

| Example | What it finds |
| --- | --- |
| `(invoice OR receipt) AND NOT draft` | Either whole word in a document without the word “draft” |
| `"annual report" AND tax` | A phrase and another word anywhere in the same document |
| `budget NEAR/10 tax` | Both words, in either order, with at most ten intervening words |
| `"uçak bileti" NEAR/5 otel` | A Turkish phrase near a second term |

Use explicit operators between terms. `NEAR/n` accepts two words or quoted phrases and distances from 0 to 1,000. It binds before `NOT`, then `AND`, then `OR`. Parentheses change the grouping. An expression can include up to 64 terms, 16 nesting levels and 8 KiB of input. Case, accents and Turkish casing follow the search settings. A negative-only match has no passage to highlight.

**Search within results** checks just the visible paths, including any current result filter. Choose the scope, enter new text and select **Search results**. Matching folders never expand into an additional recursive search. **Back to results** restores the previous list and filter. Starting a new search replaces this temporary view. Local results stay local.

**ZIP limits** apply to each archive. Each member is matched separately, so `AND` and `NEAR` cannot combine words from different files. Tapp Find reads up to 256 supported documents, 32 MiB of combined uncompressed member data and 16 MiB of extracted text. The reader skips nested ZIPs, hidden paths, links and encrypted members. It runs no OCR inside archives and writes no extracted files. Partial reads may give positive matches, and only complete documents enter the cache.

#### Smart search

Choose **Smart** and type `PDFs about security audits in Germany during the last two years`. Tapp Find shows editable rules for the topic, extension and modification window. The date checks the file timestamp. Germany is part of the topic, so a result can mention a different country. Use **Content** or a separate required text rule when a particular word must appear.

For a file-only search, try `Show me PDF files created in 2024 and larger than 1 MB`. Smart checks the extension, local creation date and size without reading the document text. One MB is 1,000,000 bytes. The year stays fixed when you save the filter. A year in a topic such as `reports about inflation in 2024` stays part of the topic unless you specify a timestamp such as `created in 2024` or `modified in 2024`.

The parser recognizes one format, one explicit size comparison and one date window in English, German, French, Spanish and Turkish. Set the search language to match the request. Double quotes protect topic text from interpretation. Saved searches recalculate relative periods when run. You can also choose **Smart** in **Search within results**.

- Without a model, Smart ranks nearby terms and recognizes common equivalents across the five languages. The built-in dictionary covers 32 groups, including travel, invoices, security audits and some country names. Other topics depend on the actual words.
- With a model, Smart also finds passages by meaning, including across languages. Exact wording gets the highest keyword score. The percentages show how strongly a passage matches the query. Smart keyword matching ignores case and accents.
- Live Smart previews use keywords only. Press **Enter** to include meaning. For Smart, Meaning and related searches with a smaller result limit, **Best matches so far** shows up to eight provisional results while ranking continues. Wait for the final list, or press Stop to work with the strongest matches found so far. The default 50,000-result ceiling and live preview limits still stop the scan early.

#### Find related documents

Select a supported document and choose **Find related documents** in Details. The search compares other documents in the original search folders, independently of the earlier query and result filter. It excludes the selected file and checks for changed metadata. Local searches stay in the local cache. For missing text, try Hybrid.

**Similar text** filters the related list to documents with substantial wording overlap. This comparison is approximate. Verify the files before treating them as duplicates. ZIP archives can appear in the results, but cannot be the starting document. **Back to results** restores the earlier view, selection and filter.

#### Search by meaning

Download [Compact](https://github.com/gokcol/Tapp/releases/download/v1.9.0/Tapp-Find-Multilingual-v1.tappmodel) (140 MiB) or [Precision](https://github.com/gokcol/Tapp/releases/download/v1.9.0/Tapp-Find-Multilingual-Precision-v1.tappmodel) (505 MiB) once. Choose **Meaning → Index & OCR → Import model…** and select the file. The app checks its SHA-256 digest and stores a local copy. No network service is used during search.

Enter a short description such as `travel expenses` or `seyahat masrafları`. You can also combine **Rules → Text content → is related to** with metadata filters. Review the excerpt and its location. The percentage measures similarity. Matches are approximate and can vary by language. Results are ranked within the configured result limit. Use **Content** for exact phrases, codes and names. Enabling the document cache allows later queries to reuse passage vectors for documents in the locations you choose.

The pack adapts [MinishLab's multilingual Model2Vec weights](https://huggingface.co/minishlab/potion-multilingual-128M/tree/73908c3438cf03b6a01bcb9611d62b23d0726f08) with [MIT attribution](docs/semantic-model-license.txt). To rebuild with Python 3.11+ and NumPy, place that revision's `tokenizer.json` and `model.safetensors` in a directory and run `python3 scripts/pack-semantic-model.py DIRECTORY Tapp-Find-Multilingual-v1.tappmodel`. The script validates both source digests.

**Index & OCR → Offline model** offers three choices. **Automatic** prefers Compact when available. **Compact** uses the original 140 MiB pack. **Precision** uses an optional 505 MiB pack with the original 32-bit weights and rechecks up to four shortlisted passages per document or ZIP member. Both share a vocabulary and can reuse the same cached passage vectors. Precision can change close scores. The larger file does not guarantee better results.

To build the Precision pack from the same verified source files, run `python3 scripts/pack-semantic-model.py --precision DIRECTORY Tapp-Find-Multilingual-Precision-v1.tappmodel`. Import the resulting file, choose the model and click **Apply**. Model files are stored separately from the index budget.

#### Index & OCR

Open **Index & OCR** below the query field. **Local index** saves a snapshot of filenames and properties. **Document cache** controls where Tapp Find saves the searchable text extracted from your files. New installations have both options turned off, along with automatic index updates, live previews and OCR. When you upgrade from a version without cache controls, your existing indexed folders become the initial **Selected folders** list.

Choose a **Document cache** setting and click **Apply**.

| Setting | What happens |
| --- | --- |
| **Disabled** | **Hybrid** and **Thorough** read documents directly. **Local** can still search indexed filenames and properties. |
| **Selected folders** | Choose **Add folders…** or **Use current folders**. One list controls both filename indexing and document caching. **Apply** indexes filenames, properties and supported document text in every folder on the list and all nested subfolders, even outside your current search. |
| **Whole disk** | Choose one mounted disk. **Hybrid** and **Thorough** cache eligible text as they read documents on that disk. Background refreshes cache text in indexed folders on that disk. Choosing a disk does not start a full disk scan. |

With **Selected folders**, the list replaces your previous filename index selection. When you confirm a change that removes folders, Tapp Find deletes their old snapshots and drops cached text, match locations and passage vectors outside the new selection. A folder inside a selected parent remains covered by that parent. Switching to **Disabled** removes all cached document content after confirmation and keeps filename snapshots available. Your original files stay intact. The database can reuse the freed space.

**Hybrid** and **Thorough** can search documents outside the cache and update cached text as they read documents in the chosen locations.

Use **Index & OCR → Cache exclusions** to limit both the filename index and the document cache. These options are off by default.

- **Exclude folders…** lets you choose multiple folders. Each exclusion covers that exact folder and all its subfolders. Other folders with the same name remain eligible.
- **Skip system files and folders** skips common operating system locations.
- **Supported documents only** keeps recognized document formats and their folder structure. It skips images even when text recognition is enabled.

Click **Apply** to refresh enabled folders and remove excluded entries from both caches. **Hybrid** and **Thorough** can still search the original files within the usual permission and format limits.

To set up filename indexing and optional background updates, follow these steps.

1. **Selected folders** sets up filename indexing automatically. With **Disabled** or **Whole disk**, choose the folders to index, enable **Local index** and click **Apply**. Open **Index & OCR** to see counts, database size and progress.
2. When a folder shows **Ready**, choose **Local** from the search mode menu to search that snapshot or any subfolder within it. For example, a ready snapshot of `Projects` covers `Projects/2026/Reports` without another index. Every search folder needs coverage by a ready snapshot. Document caching may still be running. Local verifies file identity and permissions before reusing text. It skips missing or changed documents until they are refreshed. Use **Hybrid** for a fresh scan.
3. Optionally enable **Search as you type** and choose a delay of 200, 400 or 800 ms. Three or more characters trigger a Local preview of up to 100 matches. Editing the query cancels the previous preview. **Enter** runs the full search in your selected mode. Hidden items, package contents, trash and folder totals require a manual search.
4. Use **Refresh** for manual updates or enable **Update automatically** to refresh at launch and track changes while Tapp Find is open. Changes inside a folder usually update just the affected files or subfolders. Missed or ambiguous notifications can trigger a full refresh. Background indexing skips hidden items, package contents, trash, symlinks and OCR. For OCR, run a normal content scan in the chosen language before using cached results.

The **Index** indicator stays in the footer while any folders are configured or the database occupies disk space. It shows total database size against the storage limit across all folders. Click it to open **Index & OCR** for status and controls. If a preview needs a ready index, choose **Hybrid** and press **Enter** for a fresh scan. If the index is temporarily busy, retry in a moment.

If you quit during a full refresh, Tapp Find retries unfinished folders at the next launch, including manually indexed folders that still have indexing enabled. It rechecks the files and reuses unchanged document text. You can leave automatic index updates off.

**Performance**

In **Index & OCR**, choose a preset and click **Apply**. Start with **Balanced**. Use **Eco** when other apps need memory or **Performance** when you want indexing to continue during searches.

| Preset | Document readers | Cache per connection | Background indexing | Live delay if enabled |
| --- | ---: | ---: | --- | ---: |
| **Eco** | 1 | 2 MiB | Waits for five seconds of inactivity in Tapp Find and for foreground work to finish | 800 ms |
| **Balanced** | 2 | 4 MiB | Yields to searches, match previews and Explore | 400 ms |
| **Performance** | 4 | 8 MiB | Can run alongside foreground work | 200 ms |

Changing presets preserves your storage budget and exclusions. Live delays apply only if **Search as you type** is already enabled. Under memory pressure, all presets pause background indexing and switch document reads to one at a time. Parallel reads resume as needed when pressure subsides. The cache setting is a target per database connection. Total app memory also depends on document sizes, results and the interface.

For optional offline models, Eco reads vectors as needed, saving about 8 MiB. Balanced releases the model when a search finishes. Performance can keep one model available for up to 30 seconds after its last use. Memory pressure ends that reuse early.

Enable **Show search statistics**, click **Apply** and run a search to see elapsed time, entries checked and cached documents reused. During longer searches the statistics line updates once a second while visible. Where available, **native memory** shows the resident memory of the native process during the scan and at completion. It excludes separate webview processes and can miss earlier peaks.

**Managing the index**

- **Index storage** shows the database size, percentage used, remaining budget and any space available for reuse inside the database. Choose a disk budget from 128 MiB to 8 GiB (8,192 MiB) and click **Apply**. The default is 512 MiB. Raising the budget refreshes enabled folders. Lowering it limits future growth. Changing this limit leaves memory settings unchanged.
- Use **Refresh all** or **Refresh** beside one folder to catch up after changes. **Rebuild** discards that folder's cached data and starts over after confirmation.
- **Remove** frees space for reuse inside the database. An indexed parent folder or a later search in an enabled cache location can add documents again.
- **Compact index** returns unused space to the disk and applies lossless compression to older cached text and match locations. New entries use the same compression when it saves enough space. Allow twice the database size plus 64 MiB of free disk space for temporary files. If you downgrade to a version before 2.2.2, rebuild the index to read previously compressed documents.
- **Clear entire index** deletes the database after confirmation, resets indexed folders and turns off the document cache. Your original files stay intact.
- Tapp Find indexes filenames and metadata first and reserves up to 4 MiB for filename changes. When the text budget fills, **Local** keeps searching the catalog and available text. Use **Hybrid** for complete document coverage within the supported limits.
- **Pause indexing** suspends background work until you resume. **Pause** beside a folder turns off automatic updates for that folder.
- **Performance & exclusions** applies across indexed folders. Adjust the reader count, choose when indexing pauses or set the cache to 2–16 MiB per connection.
- Exclude folder names such as `build, node_modules` and file patterns such as `*.tmp, draft-?.pdf`. Matching ignores case. `*` matches any sequence and `?` matches one character. Applying new exclusions refreshes enabled folders. Hybrid and Thorough can still find excluded files.
- The database stores unencrypted paths, file metadata, document text, match locations and passage vectors locally. Turning off **Local index** alone leaves existing data in place. Extracted text over 4 MiB can be searched directly but is omitted from the cache.

**OCR**

- **Text recognition** lists installed Tesseract languages. Choose one for this session. Tesseract reads supported images and Poppler's `pdftoppm` renders PDF pages with no extracted text. Both programs run locally and are optional. On macOS and Linux the app checks `/opt/homebrew/bin`, `/usr/local/bin` and `/usr/bin`. On Windows it checks `Tesseract-OCR`, `poppler/Library/bin` and `poppler/bin` under Program Files. OCR can misread text, especially with faint scans or an incorrect language. Scans inside pages that also contain native text may be missed.
- OCR runs serially, with a maximum of 24 megapixels per image, 50 OCR pages per PDF and 25 seconds per tool invocation. If recognition stops partway through a PDF, available text can still produce positive matches. The app flags incomplete OCR and avoids caching the partial result.

Direct searches for a phrase or exclusion in large plain-text files can read in 64 KiB blocks, with overlap to catch matches across boundaries. More complex searches, some languages and encodings, and documents being added to the cache use the full reader.

Limits per document are 32 MiB of input and 16 MiB of extracted UTF-8 text. DOCX body XML and individual PDF decompression operations have a 16 MiB limit. PDF files and presentations are limited to 2,000 pages or slides. Spreadsheets are limited to 1,024 sheets and 250,000 nonempty cells. Large or unusually sparse legacy workbooks may be skipped. The status bar summarizes skipped documents. Excerpts stay out of CSV exports and saved searches. Saving a search or filter retains your query or rules locally.

### Custom filters

Build a set of rules, open **Rules → Save as filter**, and give it a name. For example, type `PDFs over 10 MB modified last month` and save it as **Large monthly PDFs**. The preview shows the rules and options that will be saved. Relative dates update each time you search.

Select it from **Add filter** or **Saved searches → Custom filters**. When rules are already present, choose **Add to rules** to combine them or **Replace rules** to start with the saved set. The filter's match mode and search options apply to the whole set. Your folders, language and preferred search mode stay the same. Review the rules and press **Enter** to search.

Edits affect only the current search. To update a filter, save it under the same name and confirm **Replace filter**. To remove a filter or saved search, open **Saved searches**, click the trash button next to its name and confirm **Delete filter** or **Delete search**. Your files and current search stay unchanged.

### Search options

Open **Rules → Search options** to include hidden items, package contents or trash, match case, ignore accents, set a maximum depth or stop after 1 to 50,000 results. A depth of 1 searches the immediate contents of each selected folder. A limit stops the search at the first matches found, before you sort the list.

**Calculate folder sizes** temporarily uses **Thorough** mode. It totals accessible files inside each folder within the depth and visibility settings. Files count toward the total even if they don’t match your other rules. Without this option the directory’s own metadata supplies its size.

### Search modes

- **Hybrid** scans folders immediately. On Mac and Windows the system index can suggest early matches in parallel. The scan still works without an index. If you limit results, the first files found can vary between searches.
- **Local** uses only completed Tapp Find snapshots on all three platforms. Recently added or changed files may be missing until refresh.
- **Fast** uses the native index only for filename and metadata searches. It may miss unindexed files.
- **Thorough** scans the filesystem on every platform.

macOS queries Spotlight using `mdfind`. Windows uses folder-scoped WinRT queries directly against Windows Search. Index queries have a 30-second timeout. On Linux, Hybrid falls back to the filesystem scanner. Symlinks are returned but never followed. Searches respect OS access permissions. Enable Full Disk Access yourself in macOS settings if you want protected locations to be searchable.

### Folders and results

Open the location menu beside the search field. Pick a common folder, the startup disk, all internal disks, connected external drives, or **Entire computer** for all detected internal and external disks. Use **Choose folders…** for a custom selection. Drive detection depends on the operating system. The selected paths are remembered, so reselect a disk group after connecting another drive.

Use **+** beside the current location to add another folder. With multiple roots, each folder has its own chip. The star saves a favorite and **×** removes the folder from this search. Use the location menu to manage up to 10 favorites, choose **Use all favorites**, or return to one of the last 10 folders. Click a shortcut to replace the current selection, or use its **+** to add it.

The window opens at 960 × 640 and can be resized. The folder sidebar starts hidden unless you previously enabled it explicitly. Open **Appearance → Show folder sidebar** to preview it, then select **Apply**. The sidebar preference is independent of the three visual presets.

Results appear as the search runs. Select a file for details or double-click to reveal it in the file manager. Right-click or use **…** to open, reveal, copy its path or name, search or favorite its folder, or remove it from the list. Removing a result leaves the file untouched. You can hide details, switch to compact rows and export the filtered list to CSV.

| Shortcut | Action |
| --- | --- |
| Cmd/Ctrl+F | Select the search text |
| Cmd/Ctrl+, | Open Appearance (Settings… on the Mac app menu) |
| F1 | Open Help & tutorials |
| Down Arrow in either search field | Select the first visible result |
| Enter on a result | Open the file or folder |
| Cmd/Ctrl+Enter on a result | Reveal in the file manager |
| Cmd/Ctrl+C on a result | Copy its path |
| Shift+F10 | Show file actions |
| Escape | Close the active dialog, dismiss a menu, clear the focused result filter or stop a running search |

### Dialog controls

Use **×**, **Escape** or **Cancel** to discard pending edits. **Apply** saves settings and closes the dialog. **Save** stores a search or filter. Use **Close** to leave **Explore files**.

In **Index & OCR**, folder actions, **Compact index** and model imports take effect immediately. Clearing, rebuilding or removing index data asks for confirmation first. Choose **Keep index** to return to settings without changing the index. Cancelling settings cannot undo a confirmed action.

## Help and app updates

Open **Help and app information** beside the gear. On macOS, use **Help → Help & tutorials** or the **Tapp Find** menu for About, release notes, updates and settings.

- **Help & tutorials** includes examples for finding files, searching inside documents, reusing filters and troubleshooting missing results. Press **Escape** to return to your search.
- **About Tapp Find** shows your edition. Select the version to copy it for a support request.
- **What’s New** shows this version’s highlights. Expand a previous version to read its notes. Help and release notes work offline.
- **Check for Updates…** starts a check. If it fails, choose **Retry** or open the official release page.
- **Automatically check for updates** is off by default. Enable it in **Updates** to check at most once every 24 hours while Tapp Find is open, even after a failed attempt. Choose **Dismiss update notice** in the Help menu to hide the badge. **Index & OCR → Update automatically** controls folder indexing separately.

Standalone copies check GitHub for stable releases that match your operating system and processor. Microsoft Store installations use the Store for checks and updates. Tapp Find never downloads or installs an update in the background. The Store’s own automatic update settings still apply. [What an update check shares](PRIVACY.md#app-updates).

## Appearance

Click the gear in the top right to preview **Classic** (the original indigo workspace), **Minimal** (compact rows and an icons-only toolbar) or **Comfortable** (larger text and the Calico accent). Each preset keeps your System, Light or Dark theme.

Choose an accent, button style and shape, toolbar labels, text size, result spacing and row dividers. **Apply** saves the settings on this computer. **Cancel** or **Escape** discards the preview. To return to Classic and the system theme, choose **Restore defaults** and **Apply**. The **Compact rows** button above the results changes the same spacing preference.

## Natural language

English, German, French, Spanish and Turkish support common phrases for PDFs, images, size, last month, the last seven days and creation or modification dates. Try `PDFs modified last month` or `Geçen ay değiştirilen PDF dosyaları`. Quote a filename fragment to combine it with filters, as in `"annual report" PDFs`. Check the displayed filters because the parser may ignore unrecognized words in a phrase. Standalone unrecognized text matches filenames literally. Size phrases use a greater-than comparison. Edit the rule for smaller-than searches.

Use **Import language pack** beside the language selector to load a local JSON file. See [the Italian example](languages/it.json). Interface labels are in English.

## Build

The default macOS build uses GitHub releases. The `mac-app-store` Cargo feature disables independent checks for Apple distribution. Until a published Tapp Find listing ID is configured in `src-tauri/src/updates/distribution.rs`, that edition hides the App Store and review links.

Install Node.js 22+, Rust stable, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm ci
npm run tauri dev
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

GitHub Actions builds Windows NSIS installers and Linux AppImages/deb packages. Mac release builds are Developer ID signed and notarized locally without exporting signing credentials.

`npm test` checks window controls, dialog actions and cancellation. With Playwright and its browsers installed, run `node scripts/test-dialogs.browser.mjs chromium` and `node scripts/test-dialogs.browser.mjs webkit` to check keyboard focus and button visibility at the minimum window size with extra-large text. These tests use sample data and simulated desktop services.

Run `cargo test --release --manifest-path src-tauri/Cargo.toml benchmark_documents -- --ignored --nocapture` to measure first-result and total scan times. The benchmark creates temporary synthetic PDFs and multilingual text files, checks result counts and reports median timings across five runs. It excludes setup and UI rendering. Substitute `benchmark_local_index` to compare direct search, first indexing, repeated searches and Local mode. See [performance measurements](docs/ARCHITECTURE.md#repeating-the-measurements) for the 100,000 and 1,000,000 file benchmarks. Run `python3 scripts/check-document-formats.py` for the optional desktop reader and OCR checks.

## Current boundaries

Creation and access times depend on the filesystem. Hidden-item filtering checks dot-prefixed names and the native hidden flag on macOS and Windows. The app does not yet support grouped metadata rules, Finder tags or comments, Windows ACL filters or native drag-out. File deletion, renaming, Open With and Quick Look are outside this version. Windows standalone binaries are unsigned. Linux packages are built in CI.

## Contributing

Report reproducible bugs with OS, search rules, and a synthetic sample directory. Do not upload personal filenames or documents. Run the Rust and parser tests before submitting changes. New language packs should include equivalent examples and expected rules.

## License

MIT. See LICENSE.

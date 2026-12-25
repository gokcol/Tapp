# Tapp Find 2.1.0

## Lighter results and faster folder updates

- See the first matching passage and total match count immediately. Select a file to load more matches, five at a time. Large result lists refresh less often while streaming and flush on completion or cancellation.
- Moving or renaming a folder usually updates just the affected part of the local index. If the operating system drops events or reports an ambiguous change, Tapp Find checks the full folder.
- At launch, Tapp Find resumes interrupted refreshes for folders still enabled for indexing and reuses unchanged text. Live previews retry temporary database locks and distinguish them from a missing snapshot.

## Pick a performance preset

Open **Index & OCR** and choose **Eco** for lighter memory use, **Balanced** to prioritize active searches, or **Performance** for more parallel work. Balanced is the default. The presets keep your index budget, exclusions and model choice. Live search remains off unless you enable it. All presets pause background indexing under memory pressure.

Enable **Show search statistics** to see search time, entries checked, cached documents reused and native process memory when available.

## Manage index storage

The footer shows total index size against your limit. Click **Index** to open **Index & OCR** and check the percentage used and remaining budget. Choose a higher limit and click **Apply** to refresh all enabled folders automatically.

Use **Refresh all** to update every enabled folder, or choose **Refresh** or **Rebuild** beside one folder. **Remove** frees space for reuse inside the database. Choose **Clear entire index** and confirm to reclaim disk space without deleting your files.

## Return to a search

Back and Forward rerun previous criteria against current files. **Saved searches → Recent searches** holds up to ten completed searches in this session. Clear them at any time. Saved searches and custom filters stay in place.

## Compared with 2.0.1

In a synthetic search of 10,000 documents with five hits each, retained JavaScript heap growth fell from 28.33 to 13.25 MiB. The same filenames, match counts and first excerpts were returned. Updating a 20-file folder moved within a 5,020-document index took 3.37 ms instead of 108.13 ms. These measurements cover the result interface and index update work separately. [See benchmark methods and limitations](https://github.com/gokcol/Tapp/blob/v2.1.0/docs/benchmarks-2.1.0.md).

Existing indexes and the optional [Compact](https://github.com/gokcol/Tapp/releases/download/v1.9.0/Tapp-Find-Multilingual-v1.tappmodel) and [Precision](https://github.com/gokcol/Tapp/releases/download/v1.9.0/Tapp-Find-Multilingual-Precision-v1.tappmodel) packs remain compatible.

## Downloads

| Platform | Choose this file |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-2.1.0-macos-arm64.zip` · Extract the signed and notarized app and move it to Applications. |
| Windows x64 | `Tapp-Find-2.1.0-windows-x64-setup.exe` · The standalone installer is unsigned. |
| Linux x64 | `Tapp-Find-2.1.0-linux-amd64.AppImage` or `Tapp-Find-2.1.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the four downloads.

# Tapp Find 1.4.0

**File & Content Search**

Search for a phrase in spreadsheets, slide decks, web pages and scans. Choose **Content**, type the phrase and press **Enter**. Select a match to jump between highlighted excerpts.

## What's new

- Search Excel (XLS, XLSX, XLSM), PowerPoint (PPTX, PPSX), OpenDocument (ODT, ODS, ODP), HTML and XML. Spreadsheet excerpts show the sheet name and cell address. Presentation excerpts show the slide number.
- **Hybrid** checks Spotlight or Windows Search for likely matches while scanning the selected folders. Tapp Find verifies each candidate locally. **Thorough** skips the system index. Linux uses the folder scan.
- Turn on **Local index** in **Index & OCR** to speed up later searches in selected folders. The first search can take longer. Later searches check file metadata and access before reusing extracted text. The status bar shows the reuse count.
- Choose a **Text recognition** language for images and PDF pages without searchable text. OCR uses locally installed Tesseract and, for PDFs, Poppler. Both are optional and distributed separately.
- Existing name searches, filters, themes, CSV exports and the calico icon remain available.

## Privacy and limits

Both options start off. The optional SQLite index stores paths and extracted text unencrypted on this device, including OCR text. Updates happen as documents are searched. Old text can remain after files move or are deleted. **Clear entire index** removes the local database and resets all indexing choices.

The scanner reads up to 32 MiB of input and 16 MiB of extracted text per document. It searches saved spreadsheet values and presentation slide text. OCR supports PNG, JPEG, WebP and BMP images up to 24 megapixels and up to 50 scanned pages per PDF. Check the status bar for incomplete reads. See the [search guide](https://github.com/gokcol/Tapp/blob/v1.4.0/README.md#search-document-text) for setup and extraction limits.

## Downloads

| Platform | Download |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.4.0-macos-arm64.zip` · Developer ID signed and notarized |
| Windows x64 | `Tapp-Find-1.4.0-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.4.0-linux-amd64.AppImage` or `Tapp-Find-1.4.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the downloads. On macOS, unzip the app and move it into Applications. On Linux, mark the AppImage executable before opening it.

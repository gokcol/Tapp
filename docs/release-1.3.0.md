# Tapp Find 1.3.0

**File & Content Search**

Find a document by a phrase you remember. Open the **Name** menu in the search box, choose **Content**, type `annual budget` without quotes and press **Enter**. Select a result to read the highlighted passage.

## What's new

- **Content** searches text in PDFs, Word documents (DOCX), TXT, Markdown, CSV and TSV. Use the new format shortcuts to narrow the search.
- **Name + Content** checks the filename first and reads the document when needed. **Name** remains the default and keeps the existing natural-language filters.
- **Matches** shows up to five excerpts per file with a page, paragraph or line number. Move between excerpts, copy a passage or switch to **Details**. Compact rows show excerpts in the inspector.
- Add **Text content** rules for phrases, fragments, whole words, alternatives, exclusions and regular expressions. Combine them with dates, filenames and other filters. Save the combination for later.
- Document searches use a local **Thorough** scan. No cloud service or persistent content index is required. CSV exports exclude the excerpts.
- The scanner shows the first hit immediately, checks up to four small documents in parallel and processes larger files individually to reduce peak memory. It builds each PDF's page list once.

## Coverage and limits

PDFs need a readable text layer. This version does not perform OCR. Complex layouts and unusual fonts can affect extraction. Word search covers body text and tables. TXT, Markdown and delimited files are read as UTF-8 or BOM-marked UTF-16.

The scan skips unreadable files, recognized offline placeholders and documents beyond the size limits. The limits are 32 MiB per input file, 16 MiB of extracted text, 16 MiB for DOCX body XML and individual PDF decompression operations, and 2,000 pages per PDF. Check the status bar for skipped documents.

## Downloads

| Platform | Download |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.3.0-macos-arm64.zip` · Developer ID signed and notarized |
| Windows x64 | `Tapp-Find-1.3.0-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.3.0-linux-amd64.AppImage` or `Tapp-Find-1.3.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the downloads. On macOS, unzip the app and move it into Applications. On Linux, mark the AppImage executable before opening it.

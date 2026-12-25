# Tapp Find 2.0.0

## Explore your documents

Select a search result, then open **Explore** in the results toolbar. Choose the files you want to work with. Everything runs on your computer, with no extra model download or account.

- **Summary** picks key passages from up to 12 documents and highlights dates, organizations and keywords. Each item includes its source location.
- **Ask** finds passages that answer a focused question such as “When is the Atlas payment due?” Use English, German, French, Spanish or Turkish and the wording of your documents. Open the source, reveal it in its folder or copy the passage with a citation.
- **Compare** shows two versions side by side with additions, removals and changed words. Swap the versions to reverse the comparison.
- **Duplicates** groups byte-identical files and flags documents with similar text. Check up to 256 files for both, or turn off **Also check for similar text** to check up to 50,000 files for exact copies. No files are deleted.

## What to expect

Summaries and answers quote the document directly. Ask can miss paraphrases or answers split across lines. Verify the quoted passage before relying on it. Dates, organizations and keywords are suggestions.

Citations identify a page, paragraph, line, slide, spreadsheet cell, chapter or archive member where available. Opening a citation opens the original file in its associated application. Compare works on extracted text and shows the first 80 differences, with excerpts of up to 440 characters per side. Large rearrangements may be paired approximately.

Explore uses the existing document readers, size limits and OCR settings. Local mode uses cached text. For missing text, repeat the search in Hybrid mode. Exact checks read the bytes of same-size files even in Local mode. Only **Exact copies** means the file sizes and SHA-256 hashes match. Similarity percentages estimate wording overlap.

## Local performance checks

Median of five warm runs of the optimized Rust test on an Apple silicon Mac. The synthetic text files were about 8 KiB each. The timings include reading the files and converting requests and responses. They exclude the desktop interface, OCR and fixture creation.

| Operation | Files | Median |
| --- | ---: | ---: |
| Ask | 12 | 2.20 ms |
| Summary and suggested terms | 12 | 2.25 ms |
| Compare | 2 | 0.24 ms |
| Exact and similar files | 256 | 14.09 ms |
| Exact copies only | 256 | 8.18 ms |

Peak resident memory for the benchmark process was 17.9 MiB. The full app, larger documents, complex formats and OCR have different memory and timing costs. [Repeat the benchmark](https://github.com/gokcol/Tapp/blob/a63bb73335947bde07311638137fc3c57c4537b3/docs/ARCHITECTURE.md#repeating-the-measurements).

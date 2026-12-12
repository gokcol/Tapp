## Advanced document search

Tapp Find 1.8.0 adds an **Expression** search scope, more document readers and a way to search again inside a result list.

- Find receipts and invoices with `(invoice OR receipt) AND NOT draft`. Find nearby words with `budget NEAR/10 tax`. Use **Content** for exact text.
- Search text in legacy Word and PowerPoint files, EML and MSG email, EPUB books, RTF, JSON, LOG and RST files.
- Search supported documents inside a ZIP without unpacking them to disk. Excerpts identify the matching member. Words from separate members never combine to satisfy one expression.
- Use **Search within results** to check the visible items. **Back to results** restores your original list and filter.
- Browse highlighted passages in groups of five. Jump to matching pages, slides and chapters in long documents.

## When index storage fills

Tapp Find now builds the filename and metadata index before caching text. If the text cache fills, the finished filename index stays available. **Hybrid** can search documents that did not fit. An unfinished index from an older version may require **Rebuild** if there is too little room to finish the filenames.

Indexing is optional. The local database stores text unencrypted, including email and archive content when enabled. Email attachments, nested ZIPs and encrypted documents are outside this version. See the [search guide](../README.md#search-document-text) for format limits.

## Local performance checks

The table shows median engine time across five runs on an Apple silicon Mac. All files were synthetic. The timings exclude index creation and UI rendering.

| Indexed search | Matches | Median |
| --- | ---: | ---: |
| Unique filename among 1,000,000 files | 1 | 7.81 ms |
| Extension among 1,000,000 files | 1,000 | 6.08 ms |
| `annual budget` in 300 eight-page PDFs | 30 | 1.34 ms |
| `(annual NEAR/3 budget) AND NOT draft` in the same PDFs | 30 | 1.62 ms |

The million-file test used empty files and a 2 GiB budget. Creating the index took 13.9 seconds and used 355 MiB of disk. Peak resident memory for that test process was 19.7 MiB. Document extraction and the desktop interface have separate memory costs. [Repeat the benchmarks](../docs/ARCHITECTURE.md#repeating-the-measurements).

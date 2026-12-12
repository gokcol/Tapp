## Intelligent search

Select **Smart** and try `PDFs about security audits in Germany during the last two years`. Check the topic, file type and date rules before you search. The date uses the file’s modification time. Germany stays in the topic. Use a required text rule to insist on a particular word.

- Describe a search in English, German, French, Spanish or Turkish. Keep a useful combination with **Save as filter**.
- Find matching words, common translations and passages with related meaning. Smart works without a model through keyword matching and 32 built-in groups of multilingual terms. Adding a model extends discovery to other topics and languages.
- Select a document and choose **Find related documents**. The app checks other documents in the same search folders. **Similar text** shows strong wording overlaps. **Back to results** restores the earlier list, filter and selection.
- With a smaller result limit, ranked searches keep the strongest matches found across the scan. The default ceiling remains 50,000 results. Smart previews use keywords, then **Enter** adds meaning when a model is installed.

Since the [previous public release](https://github.com/gokcol/Tapp/releases/tag/v1.7.0), this version also adds Boolean and proximity expressions, ZIP and email search, older Office formats, EPUB and RTF, search within results, and navigation between matching pages. See the [search guide](https://github.com/gokcol/Tapp/blob/v1.9.0/README.md#search-document-text).

## Offline models

Existing Compact packs still work. Under **Index & OCR**, import a verified model and choose **Apply**. Automatic prefers Compact if both are available.

| Pack | Disk size | How it works |
| --- | ---: | --- |
| Compact | 140 MiB | Quantized weights and cached passage scores |
| Precision | 505 MiB | Full-precision weights and a second comparison of up to four shortlisted passages |

Both use the same multilingual model and a 24.13 MiB lookup cache. Precision can change close scores. It does not guarantee better matches. Model files use separate storage from the index. Text comparisons and model inference stay on this device.

## Performance checks

On an Apple silicon Mac, the two packs each returned the expected 90 matches across 300 short indexed documents. Median time over five warm Smart queries was 11.3 ms for Compact and 11.5 ms for Precision. The isolated test process peaked at 38.7 MiB of resident memory while exercising both packs in sequence and checking related documents. These synthetic measurements exclude UI rendering. Longer documents, OCR and uncached searches can take more time and memory.

## Upgrading

The filename-first indexing changes from [v1.8](https://github.com/gokcol/Tapp/blob/v1.9.0/docs/release-1.8.0.md) are included. If an old incomplete cache already occupies the full disk allowance, **Hybrid** can still search files directly. **Rebuild** replaces that folder’s cached entries and builds filenames first. It leaves the original files untouched.

## Downloads

| Platform | File |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.9.0-macos-arm64.zip` · extract and move Tapp Find into Applications |
| Windows x64 | `Tapp-Find-1.9.0-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.9.0-linux-amd64.AppImage` or `Tapp-Find-1.9.0-linux-amd64.deb` |

The two `.tappmodel` files are optional. Use `SHA256SUMS.txt` to verify the installers and model packs.

## Faster searches in frequently used folders

Tapp Find 1.7.0 adds a persistent local index for filenames, file attributes and supported document text on macOS, Windows and Linux. It works independently of Spotlight and Windows Search.

1. Choose a folder and open **Index & OCR → Local index → Apply**. Existing manual indexes need one refresh to add filenames. Folders with automatic updates refresh at launch.
2. When the folder shows **Ready**, choose **Local** for a snapshot search. For new files, changed documents or excluded items, use **Hybrid** or refresh the folder.
3. Turn on **Search as you type** for up to 100 local matches after three characters. Choose a delay of 200, 400 or 800 ms. **Enter** runs a full search in your selected mode.

Indexing and live previews are optional. **Update automatically** tracks file changes while the app is open. Check progress, pause and resume indexing, or rebuild an individual folder. Under **Performance & exclusions**, limit document readers, adjust the SQLite cache and database budget, exclude folders or filename patterns, and optionally wait for five seconds of inactivity in Tapp Find. The cache setting applies per connection. Overall app memory also depends on documents, results and the webview.

The index stores paths, metadata, text and vectors unencrypted on this device. Switching indexing off keeps the data. **Clear entire index** removes it. See the [search guide](https://github.com/gokcol/Tapp/blob/v1.7.0/README.md#index--ocr). The optional offline [multilingual model](https://github.com/gokcol/Tapp/blob/v1.7.0/docs/semantic-model-license.txt) is unchanged and can be imported from the 140 MiB download below.

## Performance on the test Mac

| Local search | Matches | Median time |
| --- | ---: | ---: |
| Filename among 100,000 files | 1 | 2.9 ms |
| Filename among 1,000,000 files | 1 | 9.8 ms |
| Extension among 1,000,000 files | 1,000 | 8.0 ms |
| Phrase in 300 eight-page PDFs | 30 | 2.0 ms |
| Turkish meaning search in 300 short documents with cached vectors | 30 | 21.4 ms |

These are medians of five warm engine queries on synthetic data, excluding indexing and UI rendering. The million-file benchmark used empty files and a 2 GiB storage budget. Its database occupied 354 MiB. The final build took 22.6 seconds to index them and the test process peaked at 19.7 MiB of resident memory. An earlier development run took 14.3 seconds to index the same fixture, with a 7.6 ms filename median and 19.5 MiB peak. Real document libraries and the desktop app have different costs. [Repeat the benchmarks](https://github.com/gokcol/Tapp/blob/v1.7.0/docs/ARCHITECTURE.md#repeating-the-measurements).

## Downloads

| Platform | Download |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.7.0-macos-arm64.zip` · Developer ID signed and notarized |
| Windows x64 | `Tapp-Find-1.7.0-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.7.0-linux-amd64.AppImage` or `Tapp-Find-1.7.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the downloads. On macOS, unzip the app and move it into Applications. On Linux, mark the AppImage executable before opening it.

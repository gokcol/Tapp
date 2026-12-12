## Search documents by meaning

Choose **Meaning** and describe what you need, for example “travel expenses”. Tapp Find ranks related passages and shows where to find them. You can also combine **Text content → is related to** with other rules. Similarity scores are approximate. Use **Content** for exact phrases.

Download the optional **Tapp-Find-Multilingual-v1.tappmodel** file below (140 MiB) and select it once under **Meaning → Index & OCR → Import model…**. The app verifies the file and runs the model offline. The pack is derived from [MinishLab's multilingual model](https://github.com/gokcol/Tapp/blob/v1.5.0/docs/semantic-model-license.txt). Other searches work without the pack.

## Keep selected folders up to date

- Under **Index & OCR**, enable **Local index** for the selected folders. Choose **Update automatically** to scan visible documents at launch and track changes while the app is open.
- Check document count and storage use, refresh or pause a folder, remove its cached text, or clear the entire index. Background updates skip OCR, hidden items, trash and packages.
- Indexing is off by default. When enabled, the app can store paths, extracted text and passage vectors unencrypted on your device. Turning it off keeps existing data. See the [search guide](https://github.com/gokcol/Tapp/blob/v1.5.0/README.md#search-document-text) for limits and controls.

## Windows compatibility

Windows Search now uses the native WinRT API directly, removing the PowerShell dependency. Hybrid search continues scanning if the system index is unavailable. Windows builds report required and optional App Certification Kit findings separately.

## Downloads

| Platform | Download |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.5.0-macos-arm64.zip` · Developer ID signed and notarized |
| Windows x64 | `Tapp-Find-1.5.0-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.5.0-linux-amd64.AppImage` or `Tapp-Find-1.5.0-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the downloads. On macOS, unzip the app and move it into Applications. On Linux, mark the AppImage executable before opening it.

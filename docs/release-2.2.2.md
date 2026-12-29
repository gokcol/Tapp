# Tapp Find 2.2.2

## Choose what to index

Open **Index & OCR → Document cache** and choose **Selected folders**. Click **Add folders…** to pick one or more folders, then **Apply**. Tapp Find indexes filenames, properties and supported document text throughout those folders and their subfolders. You can run a **Local** search inside any indexed subfolder without building a second index.

- **Cache exclusions** apply to both filenames and document contents. Use **Exclude folders…** to skip specific folders and their descendants. You can also skip common system files and folders or keep only supported documents and their folder structure.
- **Disabled** removes cached document text and match data after confirmation. You can still search indexed filenames and properties.
- **Whole disk** lets Tapp Find cache text on one chosen disk as you search. Choosing a disk does not start a full scan.

**Hybrid** and **Thorough** can still search uncached files directly, including files in excluded folders. Changing the cache leaves your original files intact.

## Reduce disk and memory use

- Tapp Find compresses new cached text and match locations losslessly when it saves space. Choose **Compact index** to compress older entries and return unused space to disk. Allow twice the current index size plus 64 MiB of free space for temporary files.
- **Index storage** shows the database size, remaining budget and space available for reuse. You can raise the disk limit to **8 GiB** without changing your memory settings. New installations still start at 512 MiB.
- Indexing and direct search now skip unnecessary drawing commands on large PDF pages. This reduces peak memory use on graphics-heavy documents while preserving searchable text and page references.

## Upgrading

Tapp Find keeps your existing indexed folders and storage limit. You can use your current index immediately. If you return to an earlier version, rebuild the index there. Earlier versions cannot read compressed entries.

## Downloads

| Platform | File |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-2.2.2-macos-arm64.zip` · Extract the signed and notarized app and move it to Applications. |
| Windows x64 | `Tapp-Find-2.2.2-windows-x64-setup.exe` · The standalone installer is unsigned. |
| Linux x64 | `Tapp-Find-2.2.2-linux-amd64.AppImage` or `Tapp-Find-2.2.2-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the four downloads.

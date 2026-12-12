# Tapp Find 1.1.1

**File & Content Search**

Tapp Find 1.1.1 makes large searches faster and uses less memory. It also includes the new search tools added since the previous GitHub release, 1.0.

## Performance

- Filename and extension searches skip unnecessary filesystem checks. The scanner creates full result records only for matching items.
- Large searches show the first results promptly. New matches merge into the sorted list as they arrive. Refining a result filter can reuse the previous matches.
- Indexed searches process groups of paths and reuse folder visibility checks. Searches across multiple locations still remove duplicates.
- Folder checks and CSV exports run in the background. Export writes the file in small chunks and preserves the original discovery order.

## New since 1.0

- Type a filename or a phrase such as `PDFs over 10 MB modified last month`, then edit the suggested rules. Choose **Rules → Save as filter** to reuse the rules in another folder.
- Search by name without extension, containing folder, category, phrases, words, lists, wildcards or regular expressions. Rolling dates update when you search again.
- Use the location menu to choose folders or drives. **Rules → Search options** controls accents, case, hidden items, package contents, trash, depth and result limits.
- Turn on **Calculate folder sizes** for a Thorough scan that totals the accessible files within the selected depth and visibility settings.

Existing saved searches and folder preferences remain available. Searches cover file names and metadata. Document contents are planned for a future version. Index coverage and disk access depend on operating system settings. The maximum result count is 50,000.

## Downloads

| Platform | Download |
| --- | --- |
| macOS on Apple silicon | `Tapp-Find-1.1.1-macos-arm64.zip` · Developer ID signed and notarized |
| Windows x64 | `Tapp-Find-1.1.1-windows-x64-setup.exe` · unsigned standalone installer |
| Linux x64 | `Tapp-Find-1.1.1-linux-amd64.AppImage` or `Tapp-Find-1.1.1-linux-amd64.deb` |

Use `SHA256SUMS.txt` to verify the downloads. On macOS, unzip the app and move it into Applications. On Linux, mark the AppImage executable before opening it.

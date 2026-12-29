# Tapp Find privacy policy

Effective date: 29 December 2026

Tapp Find (formerly MyFind and Calico Sleuth) is a local file-search application developed by Orhan Gökçöl.

## Files and searches

When you open the location menu, the app checks mounted volumes and available folder shortcuts on your computer. It reads file names, paths, sizes, types, attributes and timestamps in locations you select. It can query the operating system's local search index. Search results are processed on your computer and are not sent to the developer. When you choose Content, Expression, Smart, Meaning, Name + Content or a document text rule, Tapp Find can read supported files locally in the selected locations. It keeps matching excerpts in memory for display. Hybrid searches can pass a search term and folder to Spotlight or Windows Search on this device. Optional OCR sends image or PDF bytes to locally installed Tesseract and Poppler processes.

Smart search, meaning search and document comparisons run locally. Finding related documents can read the selected file and other supported documents in the original search folders. Temporary comparisons use small sets of word hashes in memory. The app does not save those sets. Importing the optional model copies its data to this device. Query and passage vectors are computed on the device. No document text or query goes to a model provider.

**Explore** reads only files you select from the results. It can reuse text in the local index. Exact duplicate checks read original files with matching sizes, including in Local mode. Questions, reports and duplicate fingerprints are processed in memory. Tapp Find does not save them to search history or send them to a model service. Copying a citation puts the passage, full file path and source location on your system clipboard. Opening a file passes its path to the associated application.

Document searches and indexing can include supported ZIP member names and text, email headers and message bodies. ZIP members are read in memory. Email attachments, remote images and linked pages are skipped. Searching within results rechecks only visible paths. The app temporarily keeps the previous result list in memory for Back and may reread a selected document to show additional passages.

The local index is off by default. If you enable it under **Index & OCR**, the app remembers selected folders and stores paths, file information, extracted text (including recognized text), match locations and passage vectors in an unencrypted SQLite database in its local application data directory. Applying **Local index** builds a snapshot of visible filenames, metadata and supported document text. Hybrid and Thorough searches can update cached text as they read changed files. Live previews are optional and search the local snapshot. If you enable automatic index updates, Tapp Find refreshes those folders at startup and tracks file changes while the app runs. The idle option uses timestamps of keyboard, pointer and scroll activity inside Tapp Find. It does not monitor other apps or log keystrokes. Pausing automatic index updates for a folder stops watching it. Removing a folder from the index deletes its cached entries. Turning indexing off or deleting an original file can leave previously indexed text on disk. Use **Clear entire index** and confirm to delete the local index and reset the folder choices. This leaves your original files and operating system indexes unchanged.

When a full index refresh starts, Tapp Find records the folder path in the local database so it can retry interrupted work at the next launch. This includes manual refreshes for folders that still have indexing enabled. The app checks system memory pressure to decide when to pause background indexing or reduce parallel document reads. If you enable **Show search statistics**, it also checks the native app process’s memory use during longer searches while the window is visible and again at completion. These readings stay on your device.

**Recent searches** keeps up to 10 distinct completed searches in memory for the current session. This includes folders, query text, rules, language, mode and search options. The history excludes results, excerpts, live previews, searches within results and related-document searches. Choose **Saved searches → Recent searches → Clear** or quit the app to remove the history. Clearing history leaves the current search, saved searches and recent folders intact.

Saved searches and filters can include the text you entered. They do not store document excerpts.

Custom filters (including rules and their options), saved searches (including query text and options), selected search folders, up to 10 favorite folders, up to 10 recent folders, appearance settings (including display density), sidebar visibility, performance settings, index exclusions, and imported language packs are stored locally. You can remove custom filters, saved searches and favorites, and clear recent folders in the app. Opening a result uses your operating system’s default application. Copy actions place the chosen name, path or excerpt on the system clipboard. CSV exports exclude document excerpts. CSV exports are written only to the destination you choose and may contain file names and paths. You control whether to share them.

## App updates

**What’s New** displays release notes bundled with Tapp Find and works offline. **Check for Updates** makes a network request. Automatic app checks are off by default. You can enable or disable **Automatically check for updates** in the **Updates** section. When enabled, Tapp Find checks daily while open and retries failed checks later. The separate **Update automatically** setting in **Index & OCR** refreshes your local file index.

Standalone copies request public release information from GitHub. GitHub receives ordinary connection details such as your IP address and the app’s user agent. Tapp Find checks compatibility on your device. Microsoft Store installations use Microsoft Store services with the app’s package identity. The app does not send searches, file names, paths, results or document contents with update checks.

Tapp Find stores the update preference, check times, the last result and release notice preferences on your device. Choosing a release link opens GitHub in your browser or the app listing in Microsoft Store. Tapp Find does not automatically download or install app updates. Microsoft Store may update apps according to its own settings.

## Accounts and data collection

Tapp Find requires no account and includes no advertising, analytics, tracking, or developer-operated cloud service. The app does not collect or transmit your searches, results, or documents to the developer.

Windows, Microsoft Store, and the Microsoft Edge WebView2 runtime may process installation, update, or diagnostic information under their own settings and privacy policies. GitHub also has its own privacy policy for repository visits, downloads, and issue reports.

## Support

Support requests are voluntary. If you create a public [GitHub issue](https://github.com/gokcol/Tapp/issues), its contents are public. Use synthetic file names and omit private paths, documents, and credentials.

Questions about this policy can be raised through the same project issue tracker without including personal information. Changes to this policy will be published in this repository with an updated effective date.

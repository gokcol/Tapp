# Tapp Find privacy policy

Effective date: 29 December 2026

Tapp Find (formerly MyFind and Calico Sleuth) is a local file-search application developed by Orhan Gökçöl.

## Files and searches

When you open the location menu, the app checks mounted volumes and available folder shortcuts on your computer. It reads file names, paths, sizes, types, attributes and timestamps in locations you select. It can query the operating system's local search index. Search results are processed on your computer and are not sent to the developer. When you choose Content, Expression, Smart, Meaning, Name + Content or a document text rule, Tapp Find can read supported files locally in the selected locations. It keeps matching excerpts in memory for display. Hybrid searches can pass a search term and folder to Spotlight or Windows Search on this device. Optional OCR sends image or PDF bytes to locally installed Tesseract and Poppler processes.

Smart search, meaning search and document comparisons run locally. Finding related documents can read the selected file and other supported documents in the original search folders. Temporary comparisons use small sets of word hashes in memory. The app does not save those sets. Importing the optional model copies its data to this device. Query and passage vectors are computed on the device. No document text or query goes to a model provider.

**Explore** reads only files you select from the results. It can reuse text in the local index. Exact duplicate checks read original files with matching sizes, including in Local mode. Questions, reports and duplicate fingerprints are processed in memory. Tapp Find does not save them to search history or send them to a model service. Copying a citation puts the passage, full file path and source location on your system clipboard. Opening a file passes its path to the associated application.

Document searches and indexing can include supported ZIP member names and text, email headers and message bodies. ZIP members are read in memory. Email attachments, remote images and linked pages are skipped. Searching within results rechecks only visible paths. The app temporarily keeps the previous result list in memory for Back and may reread a selected document to show additional passages.

**Local index** and **Document cache** are disabled on new installations. When you upgrade from a version without cache controls, the app uses your existing indexed folders as the initial **Selected folders** list under **Index & OCR**. Tapp Find remembers these choices locally. It stores index and cache data in an unencrypted SQLite database in its local application data directory.

**Local index** saves paths, visible filenames and file properties. Local searches and optional live previews can search a completed snapshot or a subfolder within it. You can refresh folders manually. If you enable automatic index updates, Tapp Find refreshes those folders at startup and tracks file changes while the app runs. Pausing automatic updates for a folder stops watching it. The idle option uses timestamps of keyboard, pointer and scroll activity inside Tapp Find. It does not monitor other apps or log keystrokes.

**Document cache** can store file paths and information, extracted text (including recognized text), match locations and passage vectors. Your choice determines which files are eligible.

- **Selected folders** uses one list for the filename index and document cache. When you click **Apply**, Tapp Find indexes filenames, properties and supported document text in every listed folder and all nested subfolders, including locations outside the current search. This list replaces the previous filename index selection. After confirmation, the app removes snapshots for folders dropped from the list and cached document data outside the new selection.
- **Whole disk** lets you choose one mounted disk. The app checks mounted volumes when you choose a disk. Selecting a disk does not start a full scan. Hybrid and Thorough can cache documents as they read them on the chosen disk. Background refreshes can cache documents in indexed folders on that disk. You choose the folders for filename indexing separately.
- **Disabled** removes all cached document text, match locations and passage vectors after confirmation. Filename snapshots remain available and you can manage filename indexing separately. Hybrid and Thorough can still read documents directly and display excerpts in memory.

When you confirm a narrower cache selection, the app removes cached documents outside it. Turning off **Local index** alone or deleting an original file can leave cached text on disk. A later search can cache text again if the folder is still covered by a selected parent folder or disk.

**Cache exclusions** under **Index & OCR** apply to both filename and document data. **Exclude folders…** lets you select one or more exact folders and excludes their subfolders too. **Skip system files and folders** excludes common operating system locations. **Supported documents only** retains recognized document formats and their directory structure. This excludes images even with OCR enabled. These options are off by default. Applying exclusions refreshes enabled folders and removes excluded entries from both caches. Hybrid and Thorough searches can still read the original files directly.

Tapp Find can compress cached text and match locations without losing information. **Compact index** can compress older entries and return unused database space to the operating system. **Clear entire index** deletes the local database after confirmation, resets indexed folders and disables the document cache. These actions leave your files and operating system indexes unchanged. Removing data from the database does not guarantee secure erasure from the storage device or backups.

When a full index refresh starts, Tapp Find records the folder path in the local database so it can retry interrupted work at the next launch. This includes manual refreshes for folders that still have indexing enabled. The app checks system memory pressure to decide when to pause background indexing or reduce parallel document reads. If you enable **Show search statistics**, it also checks the native app process’s memory use during longer searches while the window is visible and again at completion. These readings stay on your device.

**Recent searches** keeps up to 10 distinct completed searches in memory for the current session. This includes folders, query text, rules, language, mode and search options. The history excludes results, excerpts, live previews, searches within results and related-document searches. Choose **Saved searches → Recent searches → Clear** or quit the app to remove the history. Clearing history leaves the current search, saved searches and recent folders intact.

Saved searches and filters can include the text you entered. They do not store document excerpts.

Custom filters (including rules and their options), saved searches (including query text and options), selected search folders, up to 10 favorite folders, up to 10 recent folders, appearance settings (including display density), sidebar visibility, performance settings, index exclusions, and imported language packs are stored locally. You can remove custom filters, saved searches and favorites, and clear recent folders in the app. Opening a result uses your operating system’s default application. Copy actions place the chosen name, path or excerpt on the system clipboard. CSV exports exclude document excerpts. CSV exports are written only to the destination you choose and may contain file names and paths. You control whether to share them.

## App updates

**Help & tutorials**, **About Tapp Find** and **What’s New** work offline. **Check for Updates…** makes a network request. Automatic app checks are off by default. Enable **Automatically check for updates** in **Updates** to allow a check at most once every 24 hours while the app is open. A failed attempt also starts the 24-hour wait. You can retry manually. **Update automatically** in **Index & OCR** refreshes your local file index separately.

Standalone copies request public release information from GitHub. GitHub receives ordinary connection details such as your IP address and the app’s user agent. Tapp Find checks compatibility on your device. Microsoft Store installations use Microsoft Store services with the app’s package identity. The app does not send searches, file names, paths, results or document contents with update checks.

Tapp Find stores your preference, check times, the last result, which release notes you’ve seen and dismissed notices on your device. It never automatically downloads or installs app updates. A Mac App Store build leaves all update checks to Apple. Store updates follow your operating system’s settings.

Selecting a release, star or review link opens the project on GitHub or the app’s own Store page. Tapp Find does not track these clicks or submit feedback for you. Support and privacy links open the project’s GitHub pages. **Copy version** puts only the product name and version on your clipboard.

## Accounts and data collection

Tapp Find requires no account and includes no advertising, analytics, tracking, or developer-operated cloud service. The app does not collect or transmit your searches, results, or documents to the developer.

Windows, Microsoft Store, and the Microsoft Edge WebView2 runtime may process installation, update, or diagnostic information under their own settings and privacy policies. GitHub also has its own privacy policy for repository visits, downloads, and issue reports.

## Support

Support requests are voluntary. If you create a public [GitHub issue](https://github.com/gokcol/Tapp/issues), its contents are public. Use synthetic file names and omit private paths, documents, and credentials.

Questions about this policy can be raised through the same project issue tracker without including personal information. Changes to this policy will be published in this repository with an updated effective date.

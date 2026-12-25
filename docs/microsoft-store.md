# Microsoft Store release

Tapp Find uses the same unsigned MSIX submission approach as 7TXT and Bediz. Microsoft signs the package after certification. The unsigned MSIX is for Partner Center upload, not a direct-download installer.

- Reserved name: Tapp Find
- Store ID: 9P6GJDKZ9FDM
- Identity: OrhanGkl.CalicoSleuth
- Publisher: CN=A9F0208B-CC43-472D-AE82-9FE4556DC935
- Publisher display name: Orhan Gökçöl
- Submitted application version: 2.0.0
- Submitted Store package version: 2.0.0.0 (previously 1.1.0.0)
- Target: Windows 11 x64, using its system Evergreen WebView2 runtime
- Capability: runFullTrust, required for the native desktop filesystem search and Windows Search integration
- Privacy URL: https://github.com/gokcol/Tapp/blob/main/PRIVACY.md
- Support URL: https://github.com/gokcol/Tapp/issues

The package uses standard MSIX virtualization. Store and direct-download installations may have separate local settings. No background task, startup registration, network service, or additional capability is requested.

Tapp Find was reserved for this existing product on 22 November 2026. The package identity and Store ID are retained from Calico Sleuth. Version 0.1.3 uses the new display name, listing text, and Windows screenshots.

## Version 2.0 submission — 12 December 2026

[Partner Center](https://partner.microsoft.com/en-us/dashboard/products/9P6GJDKZ9FDM/overview) showed submission 4 **in certification** on 12 December 2026. Pre-processing was in progress at the last check. The earlier description-only review for the same submission was canceled to include version 2.0.0. Microsoft validated the x64 package for Windows 11 and marked the previous package for replacement. Pricing, availability, age ratings and product identity stayed the same. Automatic publication after certification is enabled.

The [submitted MSIX build](https://github.com/gokcol/Tapp/actions/runs/48983009286) comes from [commit c0f3131](https://github.com/gokcol/Tapp/commit/c0f31310727c499df30dc9ff99a36eaa9a7a8487) on `codex/store-v2.0`. It includes Smart Search fixes for calendar years and size comparisons and a corrected Windows package description.

- Package `Tapp-Find-2.0.0.0-store-x64.msix`, unsigned for Microsoft Store signing
- SHA-256 `363a23f258e716e72476cf01da71bafbe9f9ceb473377d9ffdfb3fa88754c75e`
- Packaged Windows checks passed for installation, startup, content search, Smart, index reuse, highlighted passages, cited answers and uninstall. The runner’s test folder was outside the Windows Search index, so Fast mode was tested for its coverage warning.
- Windows App Certification Kit passed overall with no required failures. The optional blocked executables check flagged process-launch references. The reviewer notes explain file opening and optional OCR.
- The [screenshot run](https://github.com/gokcol/Tapp/actions/runs/48984480460) used the same application and package source with revised sample documents. The listing uses 5 Windows screenshots at 1366 × 768.

## Version 1.0 submission — 11 December 2026

Version 1.0.0 (MSIX 1.1.0.0) was built and validated at commit `9fba3abbd76b201a99136bad069772e5da1d9ca8`. [Windows/Linux CI](https://github.com/gokcol/Tapp/actions/runs/48769373031) passed, including packaged Windows activation, favorites, recent folders, filtering, compact rows, opening folders, and context-menu checks. WACK reported overall PASS; its optional blocked-executable flag remains documented in the certification notes. The [GitHub 1.0 release](https://github.com/gokcol/Tapp/releases/tag/v1.0.0) is independent of Store publication. Submission 3 (`1152921505702678275`) was submitted on 11 December 2026. Partner Center confirmed publication of submission 3 before the listing update on 12 December 2026. The package is validated, the English description and release notes are updated, three Windows screenshots are saved, and the capability justification and reviewer testing instructions describe the new workflows. Existing pricing, availability, age ratings, icon, subtitle, and package identity are retained.

## Previous release

Submission 2 (`1152921505702619552`), Tapp Find 0.1.4 (MSIX 1.0.4.0), was confirmed published in Microsoft Store before starting submission 3 on 11 December 2026.

- [Partner Center submission](https://partner.microsoft.com/en-us/dashboard/products/9P6GJDKZ9FDM/overview)
- [Public Store listing, available after publishing](https://apps.microsoft.com/detail/9P6GJDKZ9FDM)
- [GitHub 0.1.4 release](https://github.com/gokcol/Tapp/releases/tag/v0.1.4)
- Verified release commit: `34cac5ac7436bfac747fd4b7a8993a7950a24e99`
- [Windows and Linux verification](https://github.com/gokcol/Tapp/actions/runs/47740601901)

The packaged-app tests passed installation, activation, metadata search, common-language rule interpretation, Unicode filenames, CSV formula escaping, and uninstall. Windows Search was unavailable on the hosted runner; the test verified graceful completion with that warning, not indexed-result coverage. WACK reported an overall PASS, with an optional blocked-executable scan flag for process-launch references. The PowerShell index query and full-trust desktop operations are explained in the certification notes and capability justification. Those checks applied to the previous release. Version 1.0 has its own passing build and certification submission recorded above.

## Listing copy

**Store keywords:** `file search`, `file finder`, `metadata`, `calico cat`.

The 22 November review flagged only the `Windows Search` keyword under policy 10.1.3 (Search Terms), because it names another publisher's product. That keyword was removed and the listing resubmitted on 23 November. The package was unchanged. Do not reintroduce third-party product titles as Store keywords.

### Short description

Search file names and document text on your PC. Preview matching passages, ask questions with source citations, compare versions and find duplicates. No account or cloud service required.

### Description

```text
Remember a line from a report but can’t remember its name? Search for the words you remember, read the highlighted passage and see which page it came from. Tapp Find searches files on your PC and connected drives, even when you don’t have an internet connection.

Start with a few words
Choose one or more folders, connected drives or your entire PC. Search by name, by content or both. In Smart, try “PDFs about travel expenses from the last 2 years”. Review the topic, file type and date filters before you press Enter. To search by file properties alone, try “Show me PDF files created in 2024 and larger than 1 MB”. Smart understands common requests in English, German, French, Spanish and Turkish. The interface is in English.

Look inside your files
• Search PDFs, Word documents, spreadsheets, presentations, OpenDocument files, plain text, Markdown, CSV, logs, JSON, RTF, HTML, XML and EPUB books.
• Find text in EML and MSG messages or in supported documents one level inside a ZIP archive. Email attachments and nested archives are skipped.
• Browse highlighted matches by page, slide, cell, paragraph, chapter or line where available. Copy a passage, find related documents or search again within the results.
• For precise searches, use quoted phrases, parentheses, AND, OR and NOT in Expression. Try budget NEAR/10 tax to find the two words with up to ten words between them.

Explore your results
Select files and choose Explore. All four tools work offline without an extra model.
• Summary pulls key passages from up to 12 documents and suggests dates, organizations and keywords.
• Ask a question like “When is the payment due?” and read quotes from the selected documents. Open the source or copy a passage with its citation. Answers depend on the wording in the files.
• Compare two versions side by side to see added, removed and changed text.
• Use Duplicates to tell exact copies from files with similar wording. Check up to 256 files for both or up to 50,000 for exact copies alone. Tapp Find never deletes your originals.

Refine and reuse a search
Combine names, folder names, paths, extensions, categories, sizes and creation, modification or access dates. Match all or any rules. Use wildcards, regular expressions, case and accent options, folder depth limits or folder size totals. Save a custom filter for other folders or save the whole search. Keep up to 10 favorite folders and return to 10 recent ones. You can also import language packs for interpreting file searches.

Choose how to search
Fast uses the Windows index for names and properties. Thorough scans folders directly. Hybrid combines the two. For repeat searches, turn on the optional local index and choose Local. Preview results as you type, refresh automatically while the app is open, exclude folders and set storage and performance limits.

Make it yours
Choose Classic, Minimal or Comfortable. Adjust the theme, accent, buttons, text size, row spacing and optional sidebar. Sort and filter results, open files, reveal them in File Explorer, copy paths or export the filtered list to CSV.

Optional tools and privacy
Search by meaning across languages with a separately downloaded Compact or Precision model. Text recognition for images needs a separate Tesseract installation. Scanned PDFs also need Poppler. Search and Explore run on your PC. No account, ads, tracking or subscription. The optional index stores extracted text unencrypted on this device. You can clear it in Index & OCR.

Results depend on permissions, file format and index coverage. Searches return up to 50,000 matches. Document readers accept up to 32 MiB per file and 16 MiB of extracted text. Some formats have additional limits.
```

### Product features

- Search inside PDFs, Office documents, spreadsheets, presentations, email, e-books, text files and ZIP archives.
- Use Smart in five languages to search by topic, size or date. Combine phrases with AND, OR, NOT and NEAR.
- Browse highlighted matches, search within results and find related documents.
- Explore up to 12 documents with quoted summaries, questions and answers, and source citations.
- Compare two versions side by side. Find exact copies and documents with similar wording without deleting files.
- Set rules for names, paths, types, sizes and dates. Save custom filters, searches and favorite folders.
- Choose indexed, direct or hybrid searches. Build a local index with live previews, exclusions and storage limits.
- Search by meaning with an optional offline model. Read images and scans with separately installed OCR tools.
- Choose from three presets. Customize the theme and sidebar, reveal files in File Explorer and export CSV.

### Release notes

New in Tapp Find 2.0

Select files and open Explore to read summaries, ask questions with source citations, compare two versions or check for exact copies and similar text. Explore works offline without an extra model.

Since the previous Store release, you can also search inside documents, browse highlighted matches, search within results and find related files. Try Smart in five languages, use expressions such as budget NEAR/10 tax, save custom filters and personalize the workspace. Smart also understands searches such as “PDFs created in 2024 and larger than 1 MB”.

Build an optional local index for live previews and automatic updates. Search by meaning requires a separate model. Image OCR requires Tesseract, and scanned PDFs also require Poppler.

### Desktop screenshots

1. Search inside PDFs, spreadsheets and notes. Read each highlighted match in context.
2. Ask a question in Explore and check the quoted answer against its source.
3. Search several folders, star favorites and inspect file details as results appear.
4. Turn a plain-language request into editable rules for names, dates, size and file type.
5. Open a file, reveal it in File Explorer or copy its path from the results menu.

## Version 1.5.0 package checks

The 1.5.0 build uses WinRT directly for Windows Search. Hybrid can scan when the service is unavailable. Search by meaning requires the optional local model. Background updates are opt-in and run while the app is open. The packaging job records required and optional findings separately in `WACK-summary.json`. Overall or required failures block the job. Review any remaining [optional desktop bridge warnings](https://learn.microsoft.com/en-us/windows/uwp/debug-test-perf/windows-desktop-bridge-app-tests) alongside the smoke test before submitting.

## Version 2.0 certification notes

### Full trust

Tapp Find is a packaged Win32 desktop app. It needs runFullTrust to search files and metadata in user-selected folders and drives, query Windows Search via WinRT, open or reveal selected files and export CSV. Optional features maintain a local index, watch selected folders while the app is open and run locally installed Tesseract and Poppler for OCR. The app respects existing user permissions and requires no elevation or system service.

### Additional testing information

```text
Tapp Find 2.0.0 for Windows 11 x64 uses the system WebView2 runtime. No sign-in, paid features, network access or extra software is needed for these tests.

1. In a new folder, save Project notes.txt with these two lines:
Design review
Use an amber lantern for the opening scene.
Save a second file, Revision.txt, with the same lines but replace amber with blue.
2. Launch Tapp Find. Pick the folder with the location menu. Select Thorough for a direct scan. In Name, enter notes and press Enter. Double-click a result to reveal it in File Explorer.
3. Select Content, enter opening scene and press Enter. Select Project notes.txt. Matches shows highlighted text on line 2.
4. Choose Explore. With Project notes.txt selected, choose Summary and click Summarize. In Ask, enter “What is used for the opening scene?” without quotes and click Ask. Check the passage and its source. In Compare, select both files to see the changed words. Duplicates is read-only.
5. Optional: enable Local index under Index & OCR, click Apply, wait for indexing to finish and repeat the search in Local mode. Clear the test index from Index & OCR if desired.

Fast depends on Windows Search coverage. Hybrid includes a folder scan. Meaning requires a separately imported model. Image OCR requires Tesseract and PDF OCR also requires Poppler. These optional tools are not bundled or needed for the above tests.

The Windows App Certification Kit passed overall. The optional blocked executables check flags process-launch references. The app opens user-selected paths with Windows shell APIs and can run installed OCR tools. Windows Search queries use WinRT. The app does not run search terms as commands.
```

## Packaging

The Windows CI job builds real-identity and disposable test-identity MSIX packages, validates the manifest and executable round trip, and tests the packaged app on the disposable runner. Only the real-identity unsigned package is suitable for submission. Check test reports and screenshots before submission.

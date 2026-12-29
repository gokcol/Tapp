// These notes and tutorials ship with the app. Opening them never needs a
// release lookup, an index, a file selection or an internet connection.
type Release = {
  version: string;
  title: string;
  groups: { kind: 'New' | 'Improved' | 'Fixed'; items: (string | { requiresChecks: true; text: string })[] }[];
};

export const releases: Release[] = [
  {
    version: '2.2.3', title: 'Get help without losing your search',
    groups: [
      { kind: 'New', items: [
        'Press F1 for offline tutorials on finding files, searching document text and reusing filters.',
        'Open About Tapp Find to copy your version or get support.',
      ] },
      { kind: 'Improved', items: [
        'Read earlier release notes offline. Close Help or About to return to your query, rules and selected file.',
        { requiresChecks: true, text: 'Check for updates separately. Optional daily checks show a badge you can dismiss.' },
      ] },
      { kind: 'Fixed', items: [
        'Opening Help or About leaves a running search and any open settings draft intact.',
        { requiresChecks: true, text: 'An incomplete check no longer looks like confirmation that you’re up to date.' },
      ] },
    ],
  },
  {
    version: '2.2.2', title: 'Choose what to index',
    groups: [
      { kind: 'New', items: [
        'Cache document text in selected folders, across a disk as you search, or turn caching off.',
        'Exclude folders and system files from both caches, or keep only documents and their folders.',
      ] },
      { kind: 'Improved', items: [
        'Compact the index to reclaim space or raise its limit to 8 GiB.',
        'Search any indexed subfolder in Local mode.',
      ] },
      { kind: 'Fixed', items: [
        'Indexing and searching graphics-heavy PDFs now use less peak memory.',
      ] },
    ],
  },
  {
    version: '2.2.1', title: 'Keep Tapp Find up to date',
    groups: [
      { kind: 'New', items: [
        'Read What’s New offline, including highlights from previous versions.',
        { requiresChecks: true, text: 'Optional daily checks can notify you of a new version while you work.' },
      ] },
    ],
  },
  {
    version: '2.2.0', title: 'Faster searches with less memory',
    groups: [
      { kind: 'New', items: [
        'See the best matches so far during ranked searches. Turn on Show search statistics in Index & OCR to follow progress.',
      ] },
      { kind: 'Improved', items: [
        'Hybrid starts scanning immediately. Local narrows down searches with several words sooner.',
        'Searching large text files uses less memory.',
      ] },
    ],
  },
  {
    version: '2.1.0', title: 'Manage index storage and revisit searches',
    groups: [
      { kind: 'New', items: [
        'Open Index in the status bar to check disk usage, set a limit or refresh folders.',
        'Choose Eco, Balanced or Performance in Index & OCR.',
        'Use the back and forward arrows to rerun recent searches.',
      ] },
      { kind: 'Improved', items: [
        'Moving a folder usually refreshes just the affected part of the index.',
      ] },
    ],
  },
];

export function tutorials(platform: 'macos' | 'windows' | 'linux'): { title: string; steps: string[] }[] {
  const mac = platform === 'macos';
  const modifier = mac ? '⌘' : 'Ctrl+';
  const manager = mac ? 'Finder' : platform === 'windows' ? 'File Explorer' : 'your file manager';
  return [
    {
      title: 'Find a file by name, date or size',
      steps: [
        'Open the Search in menu and select Choose folders… to pick one or more locations. Use the star to save a favorite.',
        'Choose Name and enter part of a filename. Or choose Smart, set the language to English and try “PDFs created in 2024 and larger than 1 MB”.',
        'Review the filters and press Enter. To change a condition, select its filter and choose Update results.',
      ],
    },
    {
      title: 'Find a phrase inside a document',
      steps: [
        'Change Name to Content. Type annual budget without quotes and press Enter.',
        'Select a result and open Matches to read the highlighted passages. In a long PDF, use Show matching pages to jump between pages.',
        'For words near each other, choose Expression and try budget NEAR/10 tax. The words can appear in either order with up to ten words between them.',
      ],
    },
    {
      title: 'Narrow the results',
      steps: [
        'Type in Filter results to narrow the visible names and paths instantly.',
        'To look for a second phrase inside those files, choose Search within results, select Content, enter the phrase and choose Search results.',
        'Choose Back to results to restore the earlier list and filter.',
      ],
    },
    {
      title: 'Reuse a filter or save a search',
      steps: [
        'Open Rules and combine conditions. For example, match all files with extension pdf and text containing the phrase annual budget.',
        'Choose Save as filter and give it a name. In another folder, open Add filter and select it under Custom filters.',
        'To keep the folders and query too, choose Saved searches → Save search. Reopen a saved search and press Enter to run it.',
      ],
    },
    {
      title: 'Search a folder faster next time',
      steps: [
        'Open Index & OCR → Document cache → Selected folders. Choose Add folders… or Use current folders. Subfolders are included.',
        'Set Cache exclusions before you choose Apply. The index stores filenames and extracted text unencrypted on this device.',
        'When indexing finishes, choose Local to search the saved copy. Open the index indicator to refresh folders or compact the index.',
      ],
    },
    {
      title: 'Find missing results',
      steps: [
        'Check the selected folders and clear Filter results. Switch from Local to Hybrid to include uncached files.',
        platform === 'linux'
          ? 'On Linux, Hybrid scans folders directly. Check that you have permission to read the files.'
          : `Fast uses ${mac ? 'Spotlight' : 'Windows Search'} and can miss unindexed files. Choose Thorough to scan accessible folders directly.`,
        'For scans or images, open Index & OCR and choose a recognition language. OCR needs Tesseract. Scanned PDFs also need Poppler.',
      ],
    },
    {
      title: 'Compare files or look for duplicates',
      steps: [
        'Select a result, open Explore and select a second file.',
        'Choose Compare → Compare files to see changes in the text. Or choose Duplicates → Find duplicates to check for matching files.',
        'Look for Exact copies to confirm identical files. Similar text is an estimate. Explore leaves your originals untouched.',
      ],
    },
    {
      title: 'Keyboard shortcuts',
      steps: [
        'F1 opens Help & tutorials. Escape dismisses a dialog or menu.',
        `${modifier}F selects the search text. Down Arrow moves from a search field to the first result.`,
        `Enter opens the selected item. ${modifier}Enter reveals it in ${manager}.`,
        `${modifier}C copies the selected path. Shift+F10 opens file actions.`,
        mac ? '⌘, opens Appearance. You can also choose Tapp Find → Settings…' : 'Ctrl+, opens Appearance.',
      ],
    },
  ];
}

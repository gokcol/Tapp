import { test, beforeEach, afterEach } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';
import { loadComponents } from './helpers/load-components.mjs';

const dom = new JSDOM('<!doctype html><html><body></body></html>', { url: 'http://localhost' });
for (const name of ['window', 'document', 'navigator', 'HTMLElement', 'HTMLInputElement', 'Event', 'MouseEvent', 'KeyboardEvent', 'localStorage']) {
  Object.defineProperty(globalThis, name, { configurable: true, value: dom.window[name] });
}
// jsdom exposes <dialog> but does not implement native modal behavior.
window.HTMLDialogElement.prototype.showModal ??= function () { this.open = true; };
window.HTMLDialogElement.prototype.close ??= function () { this.open = false; };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const { createElement, act } = await import('react');
const { createRoot } = await import('react-dom/client');
const calls = [];
Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
  writeText: async text => calls.push({ command: 'copy', text }),
} });
const {version: installed} = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
let updateInfo, updateResponse, updateMenu;
let indexState, nextExcerpts, nextReport, discoveryProgress, indexRequest;
let revealError, chosenFolders, exportPath, dialogError, locations, searchStart;
const { AppLayout } = loadComponents(fileURLToPath(new URL('../src/components/AppLayout.tsx', import.meta.url)), {
  '@tauri-apps/api/core': { Channel: class { constructor(handler) { this.onmessage = handler; } }, invoke: async (command, args) => {
    calls.push({ command, args });
    if (command === 'update_info') return updateInfo;
    if (command === 'check_for_updates') return updateResponse();
    if (command === 'document_tools') return { languages: ['eng', 'tur'], pdf: true };
    if (command === 'model_packs') return { compact: true, precision: false };
    if (command === 'import_model') return 'precision';
    if (command === 'index_status') return indexState;
    if (command === 'compact_document_index') return 128 * 1024 * 1024;
    if (command === 'process_memory') return 20_000_000;
    if (command === 'manage_index') return indexRequest;
    if (command === 'discover') return nextReport;
    if (command === 'match_page') return nextExcerpts;
    if (command === 'home') return '/sample';
    if (command === 'search_locations') return locations;
    if (command === 'search') return searchStart;
  } },
  '@tauri-apps/api/event': { listen: async (_name, listener) => {
    if (_name === 'app-updates') {
      updateMenu = listener;
      return () => { updateMenu = undefined; };
    }
    if (_name === 'discovery-progress') {
      discoveryProgress = listener;
      return () => { discoveryProgress = undefined; };
    }
    throw new Error('Unexpected listener: ' + _name);
  } },
  '@tauri-apps/plugin-dialog': {
    open: async () => { if (dialogError) throw Error(dialogError); return chosenFolders; },
    save: async () => exportPath,
  },
  '@tauri-apps/plugin-opener': { revealItemInDir: async path => {
    calls.push({ command: 'reveal', path });
    if (revealError) throw Error(revealError);
  } },
});
let root, container;
async function mount() {
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
  await act(async () => root.render(createElement(AppLayout)));
}
async function unmount() {
  await act(async () => root.unmount());
  container.remove();
}
beforeEach(async () => {
  updateInfo = { channel: 'github', installed, listing: true, platform: 'linux' };
  updateResponse = () => ({ ...updateInfo, available: false, version: null });
  indexState = nextExcerpts = nextReport = indexRequest = undefined;
  localStorage.clear();
  calls.length = 0;
  revealError = undefined;
  chosenFolders = ['/sample'];
  exportPath = '/sample/results.csv';
  locations = undefined;
  searchStart = undefined;
  dialogError = undefined;
  await mount();
});
afterEach(unmount);

async function libraryAction(name) {
  await click(container.querySelector('.saved-toggle'));
  await click(button(name, container.querySelector('.saved-menu')));
}

async function chooseFolders() {
  await click(container.querySelector('.scope'));
  await click(button('Choose folders…'));
}

async function enableSidebar() {
  await click(button('Appearance settings'));
  await click(container.querySelector('.sidebar-choice input'));
  await click(button('Apply', container.querySelector('dialog')));
}


test('the location picker refreshes drives, supports keyboard navigation and retains active rules', async () => {
  const trigger = container.querySelector('.scope');
  const pick = name => [...container.querySelectorAll('[role="menuitem"]')].find(item => item.querySelector('span')?.textContent === name);
  locations = {
    home: '/sample', documents: '/sample/Documents', downloads: null, desktop: null, available: ['/sample'],
    volumes: [
      {name: 'System', path: '/', startup: true, external: false},
      {name: 'Data', path: '/local', startup: false, external: false},
      {name: 'USB', path: '/portable', startup: false, external: true},
    ],
  };
  await change(queryInput(), 'reports');
  assert.equal(calls.some(call => call.command === 'search_locations'), false);
  await press(trigger, 'ArrowDown');
  assert.equal(document.activeElement.textContent, 'Choose folders…');
  await press(document.activeElement, 'ArrowDown');
  assert.equal(document.activeElement.textContent, 'Add another folder…');
  await press(document.activeElement, 'Escape');
  assert.equal(document.activeElement, trigger);
  for (const [name, paths] of [
    ['Entire computer', ['/', '/local', '/portable']], ['All local disks', ['/', '/local']],
    ['External drives', ['/portable']], ['Documents', ['/sample/Documents']],
  ]) {
    await click(trigger);
    await click(pick(name));
    assert.deepEqual(JSON.parse(localStorage.getItem('myfind-roots')), paths);
    assert.equal(document.activeElement, queryInput());
  }
  locations.volumes.pop();
  await click(trigger);
  assert.equal(pick('External drives'), undefined);
  assert.equal(searches().length, 0);
  await click(pick('Data'));
  await press(queryInput(), 'Enter');
  assert.deepEqual(lastSearch().query.roots, ['/local']);
  assert.equal(lastSearch().query.rules[0].value, 'reports');
});

test('location menu offers the system folder picker even if volume discovery fails', async () => {
  await click(container.querySelector('.scope'));
  chosenFolders = ['/pics', '/music'];
  await click(button('Choose folders…'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, chosenFolders);
});

test('search folders can be replaced, extended, removed and restored after restart', async () => {
  chosenFolders = ['/projects/one'];
  await chooseFolders();
  chosenFolders = ['/projects/two', '/projects/one'];
  await click(button('Add another folder…'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/projects/one', '/projects/two']);
  await results([]);
  await click(container.querySelector('[aria-label="Remove search folder /projects/one"]'));
  await unmount();
  await mount();
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/projects/two']);
});

test('favorites stop at ten, deduplicate Windows paths, persist and choose a search root', async () => {
  await enableSidebar();
  for (let i = 0; i < 10; i++) {
    chosenFolders = `C:\\Projects\\Folder${i}`;
    await click(button('Add favorite…'));
  }
  assert.equal(JSON.parse(localStorage.getItem('myfind-favorites')).length, 10);
  assert.equal(button('Add favorite…').disabled, true);
  await click([...container.querySelectorAll('button')].find(b => b.getAttribute('aria-label') === 'Remove favorite C:\\Projects\\Folder9'));
  chosenFolders = 'c:\\projects\\folder0\\';
  await click(button('Add favorite…'));
  assert.equal(JSON.parse(localStorage.getItem('myfind-favorites')).length, 9);
  await unmount();
  await mount();
  await click(button('Folder2'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['C:\\Projects\\Folder2']);
});

test('recent folders are unique, newest first, limited to ten and clearable', async () => {
  await enableSidebar();
  for (let i = 0; i < 12; i++) {
    chosenFolders = [`/recent/${i}`]; await click(button('Choose folder…'));
  }
  chosenFolders = ['/recent/5']; await click(button('Choose folder…'));
  const recent = JSON.parse(localStorage.getItem('myfind-recent'));
  assert.equal(recent.length, 10);
  assert.equal(recent[0], '/recent/5');
  assert.equal(new Set(recent).size, 10);
  await click(button('Clear'));
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-recent')), []);
});

test('folder shortcuts can expand the search scope or replace it with every favorite', async () => {
  await enableSidebar();
  for (const path of ['/projects/one', '/projects/two']) {
    chosenFolders = path;
    await click(button('Add favorite…'));
  }
  await click(button('Also search /projects/two'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample', '/projects/two']);
  await results([]);
  await click(button('Use all favorites'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/projects/one', '/projects/two']);
});

test('cancelled and failed folder dialogs preserve the current search location', async () => {
  await enableSidebar();
  chosenFolders = null; await click(button('Choose folder…'));
  dialogError = 'Folder picker unavailable'; await click(button('Choose folder…'));
  assert.match(container.querySelector('footer').textContent, /Folder picker unavailable/);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample']);
});

test('cancelling favorite, import and export pickers leaves settings, files and results alone', async () => {
  await enableSidebar();
  await click(button('Search'));
  await results([makeRow(1)]);
  const before = { ...localStorage };
  chosenFolders = exportPath = null;
  await click(button('Add favorite…'));
  await click(button('Export'));
  const language = container.querySelector('[aria-label="Import language pack"]');
  await act(async () => language.dispatchEvent(new Event('change', { bubbles: true })));
  await click(button('Index and OCR settings'));
  const modal = container.querySelector('dialog[open]');
  await change(modal.querySelector('[aria-label="OCR language"]'), 'tur');
  await click(button('Import model…'));
  assert.equal(modal.querySelector('[aria-label="OCR language"]').value, 'tur');
  assert.equal(modal.getAttribute('aria-busy'), 'false');
  assert.ok(!button('Cancel', modal).disabled && !button('Apply', modal).disabled);
  await click(button('Cancel', modal));
  assert.deepEqual({ ...localStorage }, before);
  assert.equal(container.querySelectorAll('.row').length, 1);
  assert.ok(!calls.some(c => ['export_csv', 'import_model'].includes(c.command)));
});

test('invalid persisted folder data falls back without breaking startup', async () => {
  await unmount();
  localStorage.setItem('myfind-roots', '{');
  localStorage.setItem('myfind-favorites', '{"invalid":true}');
  localStorage.setItem('myfind-recent', '[null,42,""]');
  await mount(); await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample']);
});

test('result actions open, copy, favorite a containing folder and change scope', async () => {
  await click(button('Search')); await results([makeRow(1)]);
  await click(container.querySelector('.row'));
  await click(button('Open')); assert.equal(calls.at(-1).command, 'open_item');
  assert.equal(calls.at(-1).args.path, '/sample/file-1.pdf');
  await click(button('Copy name')); assert.equal(calls.at(-1).text, 'file-001.pdf');
  await click(button('Copy path')); assert.equal(calls.at(-1).text, '/sample/file-1.pdf');
  await click(button('Favorite folder'));
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-favorites')), ['/sample']);
  await click(button('Use as search folder'));
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-roots')), ['/sample']);
});

test('result filtering, density, keyboard navigation and context actions work together', async () => {
  await click(button('Search')); await results([makeRow(1), makeRow(2)]);
  await change(container.querySelector('[aria-label="Filter results"]'), 'file-2');
  assert.equal(container.querySelectorAll('.row').length, 1);
  await click(container.querySelector('[aria-label="Compact rows"]'));
  assert.equal(container.querySelector('.row').style.height, '38px');
  const viewport = container.querySelector('.scroll');
  await press(viewport, 'ArrowDown');
  assert.match(container.querySelector('.details h3').textContent, /002/);
  await press(viewport, 'Enter');
  assert.equal(calls.at(-1).args.path, '/sample/file-2.pdf');
  await click(container.querySelector('[aria-label="Show details"]'));
  const row = container.querySelector('.row');
  await act(async () => row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 900, clientY: 700 })));
  assert.ok(container.querySelector('[aria-label="File actions"]'));
  await click(button('Remove from results'));
  assert.equal(container.querySelectorAll('.row').length, 0);
  await change(container.querySelector('[aria-label="Filter results"]'), '');
  assert.equal(container.querySelectorAll('.row').length, 1);
});

test('keyboard actions target the selected file and Escape returns focus from its menu', async () => {
  await click(button('Search'));
  await results([makeRow(1), makeRow(2)]);
  await press(container.querySelector('.scroll'), 'End');
  const selected = container.querySelector('.row.selected');
  assert.equal(document.activeElement, selected);
  await press(selected, 'Enter', { metaKey: true });
  assert.deepEqual(calls.at(-1), { command: 'reveal', path: '/sample/file-2.pdf' });
  await press(selected, 'c', { ctrlKey: true });
  assert.deepEqual(calls.at(-1), { command: 'copy', text: '/sample/file-2.pdf' });
  await press(selected, 'F10', { shiftKey: true });
  const menu = container.querySelector('[aria-label="File actions"]');
  assert.equal(menu.getAttribute('role'), 'menu');
  assert.equal(menu.querySelectorAll('[role=menuitem]').length, menu.querySelectorAll('button').length);
  assert.equal(document.activeElement, button('Open', menu));
  await press(document.activeElement, 'ArrowDown');
  assert.equal(document.activeElement, button('Reveal in folder', menu));
  await press(document.activeElement, 'Escape');
  assert.equal(menu.isConnected, false);
  assert.equal(document.activeElement, selected);
});

test('export respects the result filter and a filter with no matches can be cleared', async () => {
  await click(button('Search'));
  await results([makeRow(1), makeRow(2)]);
  const filter = container.querySelector('[aria-label="Filter results"]');
  await change(filter, 'file-2');
  await click(button('Export'));
  assert.deepEqual(calls.at(-1), { command: 'export_csv', args: { path: '/sample/results.csv', rows: [makeRow(2)] } });
  await change(filter, 'missing');
  assert.equal(button('Export').disabled, true);
  await click(button('Clear filter'));
  assert.equal(filter.value, '');
  assert.equal(container.querySelectorAll('.row').length, 2);
  assert.equal(searches().length, 1);
});

test('changing criteria flags old results until the search is run again', async () => {
  await change(queryInput(), 'PDF files');
  await click(button('Search'));
  await results([makeRow(1)]);
  const stale = /Showing previous results/;
  assert.doesNotMatch(container.textContent, stale);
  await change(queryInput(), 'images');
  assert.match(container.textContent, stale);
  assert.match(container.querySelector('.row').textContent, /file-001/);
  await click(button('Update results'));
  assert.equal(lastSearch().query.rules[0].op, 'regex');
  await results([]);
  assert.doesNotMatch(container.textContent, stale);
  assert.match(container.textContent, /No matches found/);
});

test('fast searches report indexed coverage after changing search mode', async () => {
  await change(container.querySelector('[aria-label="Search mode"]'), 'fast');
  await click(button('Search')); await results([]);
  assert.match(container.querySelector('footer').textContent, /Indexed coverage only/);
});

const button = (name, within = container) => {
  const found = [...within.querySelectorAll('button')].find(b => b.getAttribute('aria-label') === name || b.textContent.trim() === name);
  assert.ok(found, `Button missing: ${name}`);
  return found;
};
const queryInput = () => container.querySelector('[aria-label="Search query"]');
const queryScope = () => container.querySelector('[aria-label="Search scope"]');
const searchMode = () => container.querySelector('[aria-label="Search mode"]');
const ruleControl = (name, index = 1) => container.querySelector(`[aria-label="Rule ${index}"] [aria-label="${name}"]`);
const searchOption = name => {
  const label = [...container.querySelectorAll('.options label')].find(el => el.textContent.trim() === name);
  assert.ok(label, 'Missing search option ' + name);
  return label.querySelector('input');
};
async function click(element) {
  await act(async () => element.click());
}
async function press(element, key, options = {}) {
  await act(async () => {
    element.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...options }));
  });
}
async function change(element, value) {
  await act(async () => {
    const prototype = element.tagName === 'SELECT' ? window.HTMLSelectElement.prototype : window.HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, value);
    element.dispatchEvent(new Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
  });
}
const searches = () => calls.filter(c => c.command === 'search');
const lastSearch = () => searches().at(-1).args;
async function importPack(pack) {
  const input = container.querySelector('input[type=file]');
  Object.defineProperty(input, 'files', { configurable: true, value: [{ text: async () => JSON.stringify(pack) }] });
  await act(async () => input.dispatchEvent(new Event('change', { bubbles: true })));
}
const italian = JSON.parse(readFileSync(new URL('../languages/it.json', import.meta.url), 'utf8'));
const makeRow = i => ({ name: `file-${String(i).padStart(3, '0')}.pdf`, path: `/sample/file-${i}.pdf`, extension: 'pdf', kind: 'file', size: 12, modified: 1000, created: 1000, accessed: 1000 });
function receiveUpdate({ payload: { id, event } }) {
  searches().findLast(c => c.args.id === id)?.args.results.onmessage(event);
}
function batch(rows, scanned = rows.length, id = lastSearch().id) {
  receiveUpdate({ payload: { id, event: { type: 'batch', rows, scanned, source: 'scan' } } });
}
function finish(count, cancelled = false, id = lastSearch().id) {
  receiveUpdate({ payload: { id, event: { type: 'done', cancelled, count, seconds: 0.1, skipped: 0, limited: false, warnings: [] } } });
}
async function results(rows) {
  await act(async () => {
    batch(rows);
    finish(rows.length);
  });
}

test('first matches appear immediately, later bursts coalesce and cancellation flushes the last rows', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const count = () => container.querySelector('.resultsbar strong').textContent;
  const status = () => container.querySelector('footer').textContent;
  await click(button('Search'));
  const id = lastSearch().id;
  await act(async () => { batch([], 3); batch([makeRow(20)], 4); });
  assert.equal(count(), '1 result');
  assert.match(status(), /4 entries checked/);
  await act(async () => {
    for (let i = 0; i < 20; i++) batch([makeRow(i)], i + 5);
    batch([], 52);
  });
  assert.equal(count(), '1 result');
  await act(async () => t.mock.timers.tick(100));
  assert.equal(count(), '21 results');
  assert.match(status(), /52 entries checked/);
  await act(async () => batch([makeRow(21)], 53));
  await press(window, 'Escape');
  assert.equal(calls.at(-1).command, 'cancel');
  await act(async () => finish(22, true));
  assert.equal(count(), '22 results');
  assert.match(status(), /Stopped · 22 matches/);
  await act(async () => { batch([makeRow(22)]); finish(23); t.mock.timers.tick(1000); });
  assert.equal(count(), '22 results');
  assert.match(status(), /Stopped · 22 matches/);
  await click(button('Search'));
  await act(async () => { batch([makeRow(23)], 1, id); finish(23, false, id); });
  assert.equal(container.querySelector('.row'), null);
  assert.ok(button('Stop'));
  await results([makeRow(42)]);
  assert.equal(count(), '1 result');
  assert.equal(container.querySelector('.row').title, '/sample/file-42.pdf');
});

test('sorting, filtering, selection, removal and exports stay consistent between batches', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const report = (name, dir, size) => ({ ...makeRow(0), name, path: '/sample/' + dir + '/' + name, size });
  const a = report('Report-2.pdf', 'a', 60);
  const b = report('report-2.pdf', 'A', 40);
  const c = report('report-2.pdf', 'b', 40);
  const d = report('report-10.pdf', 'd', 80);
  const paths = () => [...container.querySelectorAll('.row')].map(row => row.title);
  await click(button('Search'));
  await act(async () => batch([a, d, makeRow(1)]));
  await change(container.querySelector('[aria-label="Filter results"]'), 'REPORT');
  await click(container.querySelector('.row'));
  await act(async () => batch([c, b]));
  await click(button('Sort by size'));
  await act(async () => t.mock.timers.tick(100));
  assert.deepEqual(paths(), [b.path, c.path, a.path, d.path]);
  assert.equal(container.querySelector('.row.selected').title, a.path);
  await click(button('Sort by name'));
  // Natural numeric order, path tiebreaks and original discovery order for
  // rows differing only in case, even after sorting by a different column.
  assert.deepEqual(paths(), [a.path, b.path, c.path, d.path]);
  await click(button('Sort by name, ascending'));
  assert.deepEqual(paths(), [d.path, c.path, a.path, b.path]);
  await act(async () => batch([report('report-3.pdf', 'e', 30), makeRow(2)]));
  await click(button('Remove from results'));
  await act(async () => finish(7));
  assert.deepEqual(paths(), [d.path, '/sample/e/report-3.pdf', c.path, b.path]);
  await click(button('Export'));
  assert.deepEqual(calls.at(-1).args.rows.map(row => row.path), [d.path, c.path, b.path, '/sample/e/report-3.pdf']);
  await click(button('Clear result filter'));
  assert.equal(paths().length, 6);
  assert.equal(paths().includes(a.path), false);
});

test('a rejected search discards both published rows and queued updates', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  let rejectSearch;
  searchStart = new Promise((_, reject) => { rejectSearch = reject; });
  await click(button('Search'));
  await act(async () => { batch([makeRow(1)]); batch([makeRow(2)]); });
  assert.ok(container.querySelector('.row'));
  await act(async () => rejectSearch(Error('Folder unavailable')));
  await act(async () => { t.mock.timers.tick(500); batch([makeRow(3)]); finish(3); });
  assert.equal(container.querySelector('.row'), null);
  assert.match(container.querySelector('footer').textContent, /Folder unavailable/);
  searchStart = undefined;
  await click(button('Search'));
  await results([makeRow(4)]);
  assert.equal(container.querySelector('.row').title, '/sample/file-4.pdf');
});

test('small batches merge into the middle of a large virtualized, filtered list', async () => {
  await click(button('Search'));
  const entry = i => ({ ...makeRow(i), modified: 1000 + i });
  const initial = Array.from({ length: 2000 }, (_, i) => entry(i * 2));
  await act(async () => batch(initial));
  await click(button('Sort by modified'));
  await click(button('Sort by modified, ascending'));
  await change(container.querySelector('[aria-label="Filter results"]'), '/sample/file-2');
  const added = [entry(2777), entry(91), entry(2457), entry(21)];
  await act(async () => { batch(added); finish(initial.length + added.length); });
  const expected = [...initial, ...added].filter(row => row.path.startsWith('/sample/file-2'))
    .sort((a, b) => b.modified - a.modified);
  const scroll = container.querySelector('.scroll');
  const rowHeight = parseFloat(container.querySelector('.row').style.height);
  for (const file of [added[0], added[2], added[3]]) {
    await act(async () => {
      scroll.scrollTop = expected.indexOf(file) * rowHeight;
      scroll.dispatchEvent(new Event('scroll'));
    });
    const visible = [...container.querySelectorAll('.row')];
    assert.ok(visible.length < 40);
    assert.ok(visible.some(row => row.title === file.path));
    for (const row of visible) {
      const index = parseFloat(row.parentElement.style.top) / rowHeight;
      assert.equal(row.title, expected[index].path);
    }
  }
  const filter = container.querySelector('[aria-label="Filter results"]');
  await change(filter, '/SAMPLE/FILE-2777');
  assert.equal(container.querySelectorAll('.row').length, 1);
  assert.equal(container.querySelector('.row').title, added[0].path);
  await change(filter, '/sample/file-2');
  assert.equal(container.querySelector('.row').title, expected[0].path);
  await change(filter, '/sample/file-91');
  assert.ok([...container.querySelectorAll('.row')].some(row => row.title === added[1].path));
  await click(button('Clear result filter'));
  assert.equal(container.querySelector('.row').title, initial.at(-1).path);
});

test('rules can be opened, added and collapsed before any query', async () => {
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  assert.equal(container.querySelectorAll('.rule').length, 1);
  assert.ok(container.querySelector('header .rules'), 'Rule editor stays in the scrollable header');
  await change(container.querySelector('[aria-label="Value"]'), 'report');
  await click(button('Rules (1)'));
  assert.equal(container.querySelector('.rules'), null);
  assert.equal(container.querySelectorAll('.rule-chip').length, 1);
  assert.match(container.querySelector('.rule-chip-edit').textContent, /Name contains .*report/);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'name', op: 'contains', value: 'report' }]);
});

test('typing and clearing update the visible rules before the search runs', async () => {
  await change(queryInput(), 'PDF files');
  assert.match(container.querySelector('.rule-chip-edit').textContent, /Extension is .*pdf/);
  await click(button('Rules (1)'));
  assert.equal(container.querySelector('[aria-label="Value"]').value, 'pdf');
  await click(button('Rules (1)'));
  await change(queryInput(), 'images');
  assert.equal(container.querySelector('.rule-chip-edit').textContent, 'Image files');
  assert.equal(searches().length, 0);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'extension', op: 'regex', value: '^(jpg|jpeg|png|gif|webp|heic|tiff|svg)$' }]);
  await results([]);
  await click(button('Clear query'));
  assert.equal(container.querySelector('.chips'), null);
  assert.equal(document.activeElement, queryInput());
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, []);
});

test('content scopes keep filenames, dates and quotes literal while Name interprets the same input', async () => {
  const phrase = 'PDFs modified last month "annual"';
  assert.deepEqual([...queryScope().options].map(o => o.textContent), ['Name', 'Content', 'Name + Content', 'Meaning', 'Expression', 'Smart']);
  assert.equal(queryScope().value, 'name');
  await change(searchMode(), 'fast');
  await change(queryInput(), phrase);
  assert.ok(button('Rules (4)'));
  for (const field of ['content', 'name_or_content']) {
    await change(queryScope(), field);
    assert.equal(searchMode().value, 'hybrid');
    assert.equal(searchMode().disabled, false);
  assert.equal(searchMode().querySelector('option[value="fast"]').disabled, true);
    assert.match(container.querySelector('.mode').title, /content/i);
    assert.equal(container.querySelectorAll('.rule-chip').length, 1);
    await press(queryInput(), 'Enter');
    assert.deepEqual(lastSearch().query.rules, [{ field, op: 'contains', value: phrase }]);
    assert.equal(lastSearch().query.mode, 'hybrid');
    await results([]);
  }
  await change(queryScope(), 'name');
  assert.equal(searchMode().value, 'fast');
  assert.equal(searchMode().disabled, false);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules.map(r => r.field), ['extension', 'modified', 'modified', 'name']);
});

test('manual content rules offer compatible comparisons and keep the selected mode until the last restriction is removed', async () => {
  await change(searchMode(), 'fast');
  await change(queryInput(), 'PDFs');
  await click(button('Rules (1)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute', 2), 'content');
  const operators = () => [...ruleControl('Operator', 2).options].map(o => o.value).sort();
  const positive = ['contains', 'contains_all', 'contains_any', 'regex', 'words'];
  assert.deepEqual(operators(), [...positive, 'expression', 'not_contains', 'not_regex', 'semantic', 'smart'].sort());
  assert.match(container.querySelector('.rule-guide').textContent, /PDF, Word, text, Markdown, CSV, Excel/);
  await change(ruleControl('Operator', 2), 'not_regex');
  await change(ruleControl('Value', 2), 'preliminary draft');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'hybrid');
  assert.deepEqual(lastSearch().query.rules[1], { field: 'content', op: 'not_regex', value: 'preliminary draft' });
  await results([]);
  await change(ruleControl('Attribute', 2), 'name_or_content');
  assert.deepEqual(operators(), positive);
  assert.equal(ruleControl('Operator', 2).value, 'contains');
  assert.equal(ruleControl('Value', 2).value, 'preliminary draft');
  await click(button('Search options'));
  await click(searchOption('Calculate folder sizes'));
  await click(ruleControl('Remove rule', 2));
  assert.equal(searchMode().disabled, true);
  assert.equal(searchMode().value, 'thorough');
  await click(searchOption('Calculate folder sizes'));
  assert.equal(searchMode().disabled, false);
  assert.equal(searchMode().value, 'fast');
});

test('blank content queries and empty manual expressions cannot start or be saved', async () => {
  for (const field of ['content', 'name_or_content']) {
    await change(queryScope(), field);
    await change(queryInput(), '  ');
    await click(button('Search'));
    assert.match(container.querySelector('footer').textContent, /enter text/i);
    assert.equal(document.activeElement, queryInput());
    await libraryAction('Save search');
    assert.equal(container.querySelector('dialog[open]'), null);
  }
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  assert.equal(ruleControl('Attribute').value, 'name_or_content');
  await change(ruleControl('Operator'), 'regex');
  await change(ruleControl('Value'), '  ');
  await click(button('Search'));
  assert.match(container.querySelector('footer').textContent, /rule 1/i);
  await click(button('Save as filter'));
  assert.equal(container.querySelector('dialog[open]'), null);
  assert.equal(searches().length, 0);
});

test('Enter runs once from a query or rule input and ignores IME composition', async () => {
  await change(queryInput(), '東京');
  await press(queryInput(), 'Enter', { isComposing: true });
  assert.equal(searches().length, 0);
  await press(queryInput(), 'Enter');
  await press(queryInput(), 'Enter');
  assert.equal(searches().length, 1);
  assert.deepEqual(lastSearch().query.rules, [{ field: 'name', op: 'contains', value: '東京' }]);
  await results([]);
  await click(button('Rules (1)'));
  const input = container.querySelector('[aria-label="Value"]');
  await change(input, '東京駅');
  await press(input, 'Enter', { isComposing: true });
  assert.equal(searches().length, 1);
  await press(input, 'Enter');
  assert.equal(searches().length, 2);
  assert.equal(lastSearch().query.rules[0].value, '東京駅');
});

test('Down Arrow moves from either search box to the first visible result in the current sort order', async () => {
  await change(queryInput(), 'file');
  await press(queryInput(), 'Enter');
  await results([makeRow(10), makeRow(2)]);
  await press(queryInput(), 'ArrowDown');
  assert.match(document.activeElement.textContent, /file-002/);
  await press(window, 'f', { metaKey: true });
  await press(queryInput(), 'ArrowDown');
  assert.match(document.activeElement.textContent, /file-002/);
  const filter = container.querySelector('[aria-label="Filter results"]');
  await change(filter, '010');
  await press(filter, 'ArrowDown');
  assert.match(document.activeElement.textContent, /file-010/);
  await press(document.activeElement, 'Enter', { ctrlKey: true });
  assert.equal(calls.at(-1).path, '/sample/file-10.pdf');
});

test('a relative date chip preserves both boundaries and removes only that interval', async () => {
  await change(queryInput(), 'PDFs modified last month "annual"');
  assert.equal(container.querySelectorAll('.rule-chip').length, 3);
  await click(button('Modified last month'));
  assert.equal(container.querySelectorAll('[aria-label="Date"]').length, 2);
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await click(button('Rules (4)'));
  assert.equal(container.querySelectorAll('.rule-chip').length, 4);
  await click(button('Rules (4)'));
  await change(container.querySelector('[aria-label="Match rules"]'), 'all');
  await click(button('Rules (4)'));
  await click(container.querySelector('[aria-label="Remove rule Modified last month"]'));
  await press(queryInput(), 'Enter');
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'extension', op: 'equals', value: 'pdf' },
    { field: 'name', op: 'contains', value: 'annual' },
  ]);
});

test('kind offers common values and still supports pattern matching', async () => {
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'folders');
  await click(button('Rules (1)'));
  assert.equal(container.querySelector('select[aria-label="Value"]').value, 'folder');
  await change(container.querySelector('[aria-label="Operator"]'), 'regex');
  await change(container.querySelector('input[aria-label="Value"]'), 'file|symlink');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{field: 'kind', op: 'regex', value: 'file|symlink'}]);
});

test('inserting a rule preserves surrounding filters and updates guidance for the focused control', async () => {
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute'), 'stem');
  await change(ruleControl('Operator'), 'words');
  await change(ruleControl('Value'), 'year end');
  await click(button('Add rule'));
  await change(ruleControl('Attribute', 2), 'category');
  assert.deepEqual([...ruleControl('Value', 2).options].map(option => option.value),
    ['image', 'video', 'audio', 'document', 'spreadsheet', 'presentation', 'archive', 'code', 'other']);
  await change(ruleControl('Value', 2), 'spreadsheet');
  await click(button('Insert rule after rule 1'));
  assert.equal(document.activeElement, ruleControl('Attribute', 2));
  await change(ruleControl('Attribute', 2), 'folder');
  await change(ruleControl('Operator', 2), 'starts_any');
  await change(ruleControl('Value', 2), 'Finance, Accounting');
  assert.match(container.querySelector('.rule-guide').textContent, /commas/);
  await act(async () => ruleControl('Value').focus());
  assert.match(container.querySelector('.rule-guide').textContent, /whole words/);
  await click(button('Rules (3)'));
  assert.match(container.querySelector('.chips').textContent, /spreadsheet/);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'stem', op: 'words', value: 'year end' },
    { field: 'folder', op: 'starts_any', value: 'Finance, Accounting' },
    { field: 'category', op: 'equals', value: 'spreadsheet' },
  ]);
});

test('list and word operators require at least one term before searching or saving', async () => {
  await change(queryInput(), 'PDF files');
  await click(button('Rules (1)'));
  await click(button('Add rule'));
  for (const op of ['contains_all', 'words', 'contains_any', 'starts_any', 'ends_any', 'equals_any']) {
    await change(ruleControl('Operator', 2), op);
    await change(ruleControl('Value', 2), op.endsWith('_any') ? ' , , ' : '  ');
    await click(button('Search'));
    assert.equal(searches().length, 0, op);
    assert.match(container.querySelector('footer').textContent, /rule 2/i);
    assert.equal(document.activeElement, ruleControl('Value', 2));
    await click(button('Save as filter'));
    assert.equal(container.querySelector('dialog[open]'), null, op);
  }
  await change(ruleControl('Operator', 2), 'not_regex');
  await change(ruleControl('Value', 2), '^draft');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules[1], { field: 'name', op: 'not_regex', value: '^draft' });
});

test('folder size calculations temporarily require a thorough scan and numeric settings respect their limits', async () => {
  const mode = container.querySelector('[aria-label="Search mode"]');
  await change(mode, 'fast');
  await click(button('Rules (0)'));
  const options = button('Search options');
  assert.equal(options.getAttribute('aria-expanded'), 'false');
  await click(options);
  assert.equal(searchOption('Ignore accents').checked, false);
  await click(searchOption('Calculate folder sizes'));
  assert.equal(mode.value, 'thorough');
  assert.equal(mode.disabled, true);
  await change(searchOption('Depth'), '1001');
  await change(searchOption('Result limit'), '0');
  await click(options);
  assert.match(options.textContent, /Calculate folder sizes/);
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'thorough');
  assert.equal(lastSearch().query.calculate_folder_sizes, true);
  assert.equal(lastSearch().query.max_depth, 1000);
  assert.equal(lastSearch().query.result_limit, 1);
  await results([]);
  await click(options);
  await click(searchOption('Calculate folder sizes'));
  await change(searchOption('Result limit'), '50001');
  assert.equal(mode.disabled, false);
  assert.equal(mode.value, 'fast');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'fast');
  assert.equal(lastSearch().query.calculate_folder_sizes, false);
  assert.equal(lastSearch().query.result_limit, 50000);
});

test('a negative size blocks the search but zero bytes is a valid size', async () => {
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'large');
  await click(button('Rules (1)'));
  await change(ruleControl('Operator'), 'equals');
  await change(ruleControl('Value'), '-1');
  await click(button('Search'));
  assert.equal(searches().length, 0);
  assert.match(container.querySelector('footer').textContent, /rule 1/i);
  await change(ruleControl('Value'), '0');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'size', op: 'equals', value: '0' }]);
});

test('Today and Yesterday presets set local midnight on the focused date rule only', async t => {
  t.mock.timers.enable({ apis: ['Date'], now: new Date(2026, 0, 1, 9, 15).getTime() });
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute'), 'modified');
  await click(button('Yesterday'));
  assert.equal(ruleControl('Date').value, '2025-12-31T00:00');
  await click(button('Add rule'));
  await change(ruleControl('Attribute', 2), 'modified');
  await change(ruleControl('Operator', 2), 'before');
  await click(button('Today'));
  assert.equal(ruleControl('Date', 2).value, '2026-01-01T00:00');
  assert.equal(document.activeElement, ruleControl('Date', 2));
  t.mock.timers.tick(86400000);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'modified', op: 'after', value: String(new Date(2025, 11, 31).getTime()) },
    { field: 'modified', op: 'before', value: String(new Date(2026, 0, 1).getTime()) },
  ]);
});

test('repeated searches refresh relative dates while an edited preset stays fixed', async t => {
  const start = new Date(2026, 9, 30, 11).getTime();
  t.mock.timers.enable({ apis: ['Date'], now: start });
  await change(queryInput(), 'modified last week');
  await click(button('Search'));
  await results([makeRow(1)]);
  t.mock.timers.tick(60_000);
  await click(button('Search'));
  assert.equal(Number(lastSearch().query.rules[1].value), start + 60_000);
  await results([makeRow(2)]);
  assert.doesNotMatch(container.textContent, /Showing previous results/);
  await click(button('New search'));
  await click(container.querySelector('.preset.week'));
  await click(button('Search'));
  const first = Number(lastSearch().query.rules[0].value);
  await results([]);
  t.mock.timers.tick(60_000);
  await click(button('Search'));
  assert.equal(Number(lastSearch().query.rules[0].value), first + 60_000);
  await results([]);
  await click(button('Modified in the last 7 days'));
  const fixed = '2026-10-12T09:20';
  await change(container.querySelector('[aria-label="Date"]'), fixed);
  t.mock.timers.tick(60_000);
  await click(button('Search'));
  assert.equal(Number(lastSearch().query.rules[0].value), new Date(fixed).getTime());
});

test('editing an interpreted rule preserves it through collapse, new text and individual removal', async () => {
  await change(queryInput(), 'PDF files');
  await click(container.querySelector('.rule-chip-edit'));
  const value = container.querySelector('[aria-label="Value"]');
  assert.equal(document.activeElement, value);
  await change(value, 'docx');
  assert.equal(queryInput().value, '');
  await click(button('Rules (1)'));
  await change(queryInput(), 'budget');
  await change(queryInput(), 'invoice');
  assert.equal(container.querySelectorAll('.rule-chip').length, 2);
  await click(button('Search'));
  const extension = { field: 'extension', op: 'equals', value: 'docx' };
  assert.deepEqual(lastSearch().query.rules.find(r => r.field === 'extension'), extension);
  assert.deepEqual(lastSearch().query.rules.find(r => r.field === 'name'), { field: 'name', op: 'contains', value: 'invoice' });
  await results([]);
  await click(container.querySelector('.chips [aria-label^="Remove rule Name"]'));
  assert.equal(container.querySelectorAll('.rule-chip').length, 1);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [extension]);
});

test('quick searches and filters build editable rules and Clear all removes both typed and manual criteria', async () => {
  const pdf = container.querySelector('.preset.pdf');
  await click(pdf);
  assert.equal(pdf.getAttribute('aria-pressed'), 'true');
  await click(pdf);
  assert.equal(pdf.getAttribute('aria-pressed'), 'false');
  assert.equal(container.querySelector('.chips'), null);
  await click(pdf);
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'large');
  assert.equal(searches().length, 0);
  assert.match(container.querySelector('.chips').textContent, /100 MB/);
  await click(container.querySelectorAll('.rule-chip-edit')[1]);
  const size = container.querySelector('.rule-size input');
  assert.equal(document.activeElement, size);
  assert.equal(size.value, '100');
  assert.equal(container.querySelector('[aria-label="Size unit"]').value, 'MB');
  await change(size, '1.5');
  await change(container.querySelector('[aria-label="Size unit"]'), 'GB');
  await click(button('Rules (2)'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'extension', op: 'equals', value: 'pdf' },
    { field: 'size', op: 'greater', value: '1500000000' },
  ]);
  await results([]);
  await change(queryInput(), 'annual');
  await click(button('Clear all'));
  assert.equal(queryInput().value, '');
  assert.equal(container.querySelector('.chips'), null);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, []);
});

test('extension presets replace incompatible choices for all rules and combine for any rule', async () => {
  const quick = container.querySelector('[aria-label="Add quick filter"]');
  await change(queryInput(), 'PDFs larger than 2 MB');
  await change(quick, 'images');
  await change(quick, 'images');
  assert.equal(container.querySelectorAll('.rule-chip').length, 2);
  assert.match(container.querySelector('.chips').textContent, /Image files/);
  await click(button('Rules (2)'));
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await click(button('Rules (2)'));
  await change(quick, 'pdf');
  assert.equal(container.querySelectorAll('.rule-chip').length, 3);
  await click(container.querySelector('.chips [aria-label^="Remove rule Size"]'));
  await click(button('Search'));
  assert.equal(lastSearch().query.any, true);
  assert.deepEqual(lastSearch().query.rules.map(r => r.op), ['regex', 'equals']);
});

const customOptions = () => [...container.querySelectorAll('[aria-label="Add quick filter"] optgroup[label="Custom filters"] option')];
async function nameFilter(name) {
  await click(button('Save as filter'));
  const dialog = container.querySelector('dialog[open]');
  assert.match(dialog.textContent, /Filter name/);
  await change(dialog.querySelector('input'), name);
  return dialog;
}
async function saveFilter(name) {
  const dialog = await nameFilter(name);
  await click(button('Save', dialog));
  assert.equal(container.querySelector('dialog[open]'), null);
}

test('a saved rolling period remains a single rule, clamps to month end and advances on every run', async t => {
  const may = new Date(2024, 4, 31, 15, 27, 12, 345).getTime();
  t.mock.timers.enable({ apis: ['Date'], now: may });
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute'), 'accessed');
  await change(ruleControl('Operator'), 'within');
  assert.equal(ruleControl('Value').value, '7');
  assert.equal(ruleControl('Time unit').value, 'days');
  assert.deepEqual([...ruleControl('Time unit').options].map(option => option.value),
    ['hours', 'days', 'weeks', 'months', 'years']);
  await change(ruleControl('Value'), '1200');
  assert.equal(ruleControl('Value').value, '1000');
  await change(ruleControl('Value'), '3');
  await change(ruleControl('Time unit'), 'months');
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await saveFilter('Last quarter');
  const [filter] = JSON.parse(localStorage.getItem('myfind-custom-filters'));
  assert.deepEqual(filter.rules, [{ field: 'accessed', op: 'within', value: '3 months' }]);
  await unmount();
  await mount();
  await libraryAction('Last quarter');
  assert.match(container.querySelector('.chips').textContent, /Accessed in the last 3 months/);
  await click(button('Search'));
  const february = new Date(2024, 1, 29, 15, 27, 12, 345).getTime();
  assert.equal(lastSearch().query.any, true);
  assert.deepEqual(lastSearch().query.rules, [{ field: 'accessed', op: 'within', value: february + ',' + may }]);
  await results([makeRow(1)]);
  const june = new Date(2024, 5, 1, 8).getTime();
  t.mock.timers.tick(june - may);
  await click(button('Search'));
  const march = new Date(2024, 2, 1, 8).getTime();
  assert.deepEqual(lastSearch().query.rules, [{ field: 'accessed', op: 'within', value: march + ',' + june }]);
  await results([makeRow(1)]);
  assert.doesNotMatch(container.textContent, /Showing previous results/);
});

test('a custom content filter restores its scope and can also narrow an existing filename search', async () => {
  const phrase = 'last week';
  await change(queryScope(), 'content');
  await change(queryInput(), phrase);
  await click(button('Rules (1)'));
  await saveFilter('Project notes');
  await unmount();
  await mount();
  await change(searchMode(), 'fast');
  await libraryAction('Project notes');
  assert.equal(queryScope().value, 'content');
  assert.equal(queryInput().value, '');
  await click(button('Search'));
  const content = { field: 'content', op: 'contains', value: phrase };
  assert.deepEqual(lastSearch().query.rules, [content]);
  await results([]);
  await click(button('Clear all'));
  assert.equal(queryScope().value, 'name');
  assert.equal(searchMode().value, 'fast');
  await change(queryInput(), 'PDFs');
  await libraryAction('Project notes');
  await click(button('Add to rules'));
  assert.equal(queryScope().value, 'name');
  assert.equal(queryInput().value, 'PDFs');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'hybrid');
  assert.deepEqual(lastSearch().query.rules, [{ field: 'extension', op: 'equals', value: 'pdf' }, content]);
});

test('legacy custom filters keep their rules and use defaults for new settings', async () => {
  await unmount();
  const legacy = {
    name: 'Work in progress', rules: [{ field: 'name', op: 'starts', value: 'draft' }],
    any: false, sensitive: true, hidden: true, packages: false, depth: 5,
  };
  localStorage.setItem('myfind-custom-filters', JSON.stringify([legacy]));
  await mount();
  await change(queryScope(), 'content');
  await libraryAction('Work in progress');
  assert.equal(queryScope().value, 'name');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query, {
    roots: ['/sample'], rules: legacy.rules, mode: 'hybrid', language: 'en', any: false, hidden: true,
    packages: false, case_sensitive: true, max_depth: 5, diacritics_sensitive: true, include_trash: false,
    calculate_folder_sizes: false, result_limit: 50000,
  });
});

test('custom filters restore typed and manual rules in another folder without changing the current mode or language', async () => {
  await click(button('Rules (0)'));
  assert.equal(button('Save as filter').disabled, true);
  await click(button('Rules (0)'));
  await change(queryInput(), 'PDFs');
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'large');
  await click(button('Rules (2)'));
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await click(button('Search options'));
  for (const option of ['Hidden items', 'Package contents', 'Case sensitive', 'Ignore accents', 'Include trash']) {
    await click(searchOption(option));
  }
  await change(searchOption('Depth'), '4');
  await change(searchOption('Result limit'), '80');
  await saveFilter('Review files');
  const saved = localStorage.getItem('myfind-custom-filters');
  assert.ok(saved);
  await unmount();
  await mount();
  chosenFolders = ['/other'];
  await chooseFolders();
  await change(container.querySelector('[aria-label="Search mode"]'), 'thorough');
  await change(container.querySelector('[aria-label="Search language"]'), 'tr');
  assert.deepEqual(customOptions().map(o => o.textContent), ['Review files']);
  await change(container.querySelector('[aria-label="Add quick filter"]'), customOptions()[0].value);
  assert.equal(queryInput().value, '');
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'tr');
  if (!container.querySelector('.rules')) await click(button('Rules (2)'));
  await change(container.querySelector('[aria-label="Value"]'), 'docx');
  assert.equal(localStorage.getItem('myfind-custom-filters'), saved);
  await click(button('Clear all'));
  await libraryAction('Review files');
  assert.equal(searches().length, 0);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query, {
    roots: ['/other'], mode: 'thorough', any: true, hidden: true, packages: true, case_sensitive: true, max_depth: 4,
    language: 'tr', diacritics_sensitive: false, include_trash: true, calculate_folder_sizes: false, result_limit: 80,
    rules: [
      { field: 'extension', op: 'equals', value: 'pdf' },
      { field: 'size', op: 'greater', value: '100000000' },
    ],
  });
});

test('applying a custom filter to an existing query lets the user cancel, add or replace rules', async () => {
  await change(queryInput(), 'PDFs');
  await click(button('Rules (1)'));
  await saveFilter('Just PDFs');
  await click(button('Clear all'));
  await change(queryInput(), 'budget');
  const apply = async action => {
    await libraryAction('Just PDFs');
    await click(button(action, container.querySelector('dialog[open]')));
    assert.equal(container.querySelector('dialog[open]'), null);
  };
  await apply('Cancel');
  assert.equal(queryInput().value, 'budget');
  assert.ok(button('Rules (1)'));
  await apply('Add to rules');
  assert.equal(searches().length, 0);
  await click(button('Search'));
  const pdf = { field: 'extension', op: 'equals', value: 'pdf' };
  assert.deepEqual(lastSearch().query.rules, [{ field: 'name', op: 'contains', value: 'budget' }, pdf]);
  await results([]);
  await apply('Replace rules');
  assert.equal(queryInput().value, '');
  assert.equal(searches().length, 1);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [pdf]);
});

test('custom filter names ignore case and outer whitespace, and replacing or deleting requires confirmation', async () => {
  await change(queryInput(), 'original');
  await click(button('Rules (1)'));
  await saveFilter('Reports');
  const initial = localStorage.getItem('myfind-custom-filters');
  await click(button('Clear all'));
  await change(queryInput(), 'updated');
  await click(button('Rules (1)'));
  const duplicate = await nameFilter('  REPORTS  ');
  assert.ok(button('Replace filter', duplicate));
  assert.equal(localStorage.getItem('myfind-custom-filters'), initial);
  await click(button('Cancel', duplicate));
  assert.equal(localStorage.getItem('myfind-custom-filters'), initial);
  const replacing = await nameFilter('  REPORTS  ');
  await click(button('Replace filter', replacing));
  await unmount();
  await mount();
  assert.equal(customOptions().length, 1);
  const name = customOptions()[0].textContent;
  assert.equal(name.toLowerCase(), 'reports');
  await libraryAction(name);
  assert.equal(searches().length, 0);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'name', op: 'contains', value: 'updated' }]);
  await results([]);
  await libraryAction('Remove filter ' + name);
  await click(button('Cancel', container.querySelector('dialog[open]')));
  assert.equal(customOptions().length, 1);
  await libraryAction('Remove filter ' + name);
  await click(button('Delete filter', container.querySelector('dialog[open]')));
  await unmount();
  await mount();
  assert.equal(customOptions().length, 0);
  await click(container.querySelector('.saved-toggle'));
  assert.doesNotMatch(container.querySelector('.saved-menu').textContent, /reports/i);
  assert.equal(searches().length, 1);
});

for (const kind of ['custom filter', 'saved search']) {
  test('last month in a ' + kind + ' is evaluated at run time, including when saved before the first search', async t => {
    const march = new Date(2026, 2, 31, 12).getTime();
    t.mock.timers.enable({ apis: ['Date'], now: march });
    await change(queryInput(), 'created last month');
    if (kind === 'custom filter') {
      await click(button('Rules (2)'));
      await saveFilter('Monthly review');
    } else {
      await libraryAction('Save search');
      await change(container.querySelector('dialog[open] input'), 'Monthly review');
      await click(button('Save'));
    }
    await unmount();
    await mount();
    await libraryAction('Monthly review');
    assert.equal(searches().length, 0);
    t.mock.timers.tick(new Date(2026, 3, 1, 12).getTime() - march);
    await click(button('Search'));
    assert.deepEqual(lastSearch().query.rules, [
      { field: 'created', op: 'after', value: String(new Date(2026, 2, 1).getTime() - 1) },
      { field: 'created', op: 'before', value: String(new Date(2026, 3, 1).getTime()) },
    ]);
  });
}

test('a search saved before the first run restores its scope, rules, language and options after restart', async () => {
  chosenFolders = ['/work', '/archive'];
  await chooseFolders();
  await change(container.querySelector('[aria-label="Search language"]'), 'de');
  await change(container.querySelector('[aria-label="Search mode"]'), 'thorough');
  await change(queryInput(), 'PDF-Dateien über 4 MB');
  await click(button('Rules (2)'));
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await click(button('Search options'));
  for (const option of ['Hidden items', 'Package contents', 'Case sensitive', 'Ignore accents', 'Include trash', 'Calculate folder sizes']) {
    await click(searchOption(option));
  }
  await change(searchOption('Depth'), '7');
  await change(searchOption('Result limit'), '1000');
  await libraryAction('Save search');
  const name = container.querySelector('dialog[open] input');
  await change(name, '  ');
  assert.equal(button('Save').disabled, true);
  await change(name, 'Big documents');
  await click(button('Save'));
  assert.equal(container.querySelector('dialog[open]'), null);
  assert.equal(searches().length, 0);
  await unmount();
  await mount();
  chosenFolders = ['/sample'];
  await chooseFolders();
  await libraryAction('Big documents');
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'de');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query, {
    roots: ['/work', '/archive'], mode: 'thorough', any: true, hidden: true, packages: true,
    case_sensitive: true, max_depth: 7,
    language: 'de', diacritics_sensitive: false, include_trash: true, calculate_folder_sizes: true, result_limit: 1000,
    rules: [
      { field: 'extension', op: 'equals', value: 'pdf' },
      { field: 'size', op: 'greater', value: '4000000' },
    ],
  });
});

test('a saved Name + Content search restores literal text, extra filters and the original mode preference', async () => {
  await change(searchMode(), 'fast');
  await change(queryScope(), 'name_or_content');
  const phrase = 'modified last month';
  await change(queryInput(), phrase);
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'pdf');
  await libraryAction('Save search');
  await change(container.querySelector('dialog[open] input'), 'Review notes');
  await click(button('Save'));
  await unmount();
  await mount();
  await libraryAction('Review notes');
  assert.equal(queryScope().value, 'name_or_content');
  assert.equal(queryInput().value, phrase);
  assert.equal(searchMode().disabled, false);
  assert.equal(searchMode().querySelector('option[value="fast"]').disabled, true);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'name_or_content', op: 'contains', value: phrase },
    { field: 'extension', op: 'equals', value: 'pdf' },
  ]);
  await results([]);
  await change(queryScope(), 'name');
  assert.equal(searchMode().value, 'fast');
});

test('search history reruns submitted criteria, restores folders and branches after going back', async () => {
  chosenFolders = ['/work', '/projects'];
  await chooseFolders();
  await change(queryScope(), 'content');
  await change(searchMode(), 'thorough');
  await change(queryInput(), 'contract terms');
  await change(container.querySelector('[aria-label="Add quick filter"]'), 'pdf');
  await press(queryInput(), 'Enter');
  const first = lastSearch().query;
  await change(queryInput(), 'draft edited while running');
  await results([makeRow(1)]);
  await click(button('New search'));
  chosenFolders = ['/archive'];
  await chooseFolders();
  await change(queryInput(), 'invoices');
  await press(queryInput(), 'Enter');
  const second = lastSearch().query;
  await results([makeRow(2)]);
  await click(button('Previous search'));
  assert.equal(searches().length, 3);
  assert.deepEqual(lastSearch().query, first);
  assert.equal(queryScope().value, 'content');
  assert.equal(queryInput().value, 'contract terms');
  assert.equal(button('Previous search').disabled, true);
  assert.equal(container.querySelector('.row'), null);
  await results([]);
  await click(button('Next search'));
  assert.deepEqual(lastSearch().query, second);
  await results([]);
  await click(button('Previous search'));
  await results([]);
  await change(queryInput(), 'new branch');
  await press(queryInput(), 'Enter');
  await results([]);
  assert.equal(button('Next search').disabled, true);
  await press(button('Saved searches'), 'ArrowUp');
  assert.match(document.activeElement.textContent, /invoices/);
  await click(document.activeElement);
  assert.deepEqual(lastSearch().query, second);
  assert.equal(searches().length, 7);
});

test('recent searches are session-only, deduplicated and limited to ten completed searches', async () => {
  for (let i = 0; i <= 10; i++) {
    await change(queryInput(), 'private-' + i);
    await press(queryInput(), 'Enter');
    await results([]);
  }
  await change(queryInput(), 'private-3');
  await press(queryInput(), 'Enter');
  await results([]);
  await change(queryInput(), 'cancelled');
  await press(queryInput(), 'Enter');
  await act(async () => finish(0, true));
  assert.doesNotMatch(JSON.stringify(localStorage), /private-/);
  await click(button('Saved searches'));
  const recent = [...container.querySelectorAll('.history-item button')];
  assert.equal(recent.length, 10);
  assert.match(recent[0].textContent, /private-3/);
  assert.doesNotMatch(container.querySelector('.saved-menu').textContent, /private-0|cancelled/);
  await click(recent[1]);
  assert.equal(queryInput().value, 'private-10');
  await results([makeRow(1)]);
  const folders = localStorage.getItem('myfind-recent');
  await libraryAction('Clear recent searches');
  assert.equal(container.querySelector('.history-arrows'), null);
  assert.equal(container.querySelectorAll('.row').length, 1);
  assert.equal(localStorage.getItem('myfind-recent'), folders);
  await press(queryInput(), 'Enter');
  await results([]);
  assert.ok(container.querySelector('.history-arrows'));
  await unmount();
  await mount();
  assert.equal(container.querySelector('.history-arrows'), null);
});

test('search history resolves relative dates at replay and skips failed searches', async t => {
  const march = new Date(2026, 2, 31, 12).getTime();
  t.mock.timers.enable({ apis: ['Date'], now: march });
  await change(queryInput(), 'created last month');
  await press(queryInput(), 'Enter');
  await results([]);
  await change(queryInput(), 'failed attempt');
  searchStart = Promise.reject(Error('Unavailable'));
  await press(queryInput(), 'Enter');
  searchStart = undefined;
  t.mock.timers.tick(new Date(2026, 3, 1, 12).getTime() - march);
  await click(button('Previous search'));
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'created', op: 'after', value: String(new Date(2026, 2, 1).getTime() - 1) },
    { field: 'created', op: 'before', value: String(new Date(2026, 3, 1).getTime()) },
  ]);
  await results([]);
  await click(button('Saved searches'));
  assert.equal(container.querySelectorAll('.history-item').length, 1);
});

test('live previews and refinements stay out of history and Back to results is instant', async t => {
  await unmount();
  localStorage.setItem('tapp-index-folders', JSON.stringify(['/sample']));
  localStorage.setItem('tapp-performance', JSON.stringify({ live: 200 }));
  await mount();
  t.mock.timers.enable({ apis: ['setTimeout'] });
  await change(queryInput(), 'first');
  await act(async () => { t.mock.timers.tick(300); });
  assert.equal(lastSearch().query.live_preview, true);
  await results([]);
  assert.equal(container.querySelector('.history-arrows'), null);
  await press(queryInput(), 'Enter');
  await results([makeRow(1)]);
  await click(button('Search within results'));
  await change(container.querySelector('[aria-label="Refinement query"]'), 'invoice');
  await click(button('Search results'));
  await results([]);
  await click(button('Back to results'));
  assert.equal(container.querySelectorAll('.row').length, 1);
  assert.equal(searches().length, 3);
  await click(button('Saved searches'));
  assert.equal(container.querySelectorAll('.history-item').length, 1);
  assert.match(container.querySelector('.history-item').textContent, /first/);
});

test('legacy saved searches restore stored rules without interpreting the display name', async () => {
  await unmount();
  const legacy = { name: 'Images', roots: ['/archive'], rules: [{ field: 'name', op: 'starts', value: 'IMG_' }] };
  localStorage.setItem('myfind-saved', JSON.stringify([legacy]));
  await mount();
  await change(queryScope(), 'name_or_content');
  await libraryAction('Images');
  assert.equal(queryScope().value, 'name');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query, {
    roots: legacy.roots, rules: legacy.rules, mode: 'hybrid', any: false, hidden: false, packages: false,
    case_sensitive: false, max_depth: 100,
    language: 'en', diacritics_sensitive: true, include_trash: false, calculate_folder_sizes: false, result_limit: 50000,
  });
});

test('language packs import, parse and remain selectable after remount', async () => {
  await importPack(italian);
  assert.match(container.querySelector('footer').textContent, /Language pack imported/);
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'it');
  assert.equal(JSON.parse(localStorage.getItem('myfind-languages')).it.name, italian.name);
  await change(queryInput(), 'pdf');
  await click(button('Search'));
  assert.equal(lastSearch().query.rules[0].value, 'pdf');
  await unmount();
  await mount();
  const language = container.querySelector('[aria-label="Search language"]');
  assert.ok([...language.options].some(option => option.value === 'it'));
  await change(language, 'it');
  await change(queryInput(), 'immagini');
  await click(button('Search'));
  assert.equal(lastSearch().query.rules[0].op, 'regex');
});

test('malformed regex imports report an error without persisting the pack', async () => {
  await importPack({ ...italian, pdf: '[' });
  assert.match(container.querySelector('footer').textContent, /SyntaxError/);
  assert.equal(localStorage.getItem('myfind-languages'), null);
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'en');
  await importPack(italian);
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'it');
});

test('keyboard shortcuts and sidebar action focus the search input', async () => {
  await change(queryInput(), 'notes');
  for (const modifier of ['ctrlKey', 'metaKey']) {
    queryInput().blur();
    await press(window, 'f', { [modifier]: true });
    assert.equal(document.activeElement, queryInput());
    assert.deepEqual([queryInput().selectionStart, queryInput().selectionEnd], [0, 5]);
  }
  await click(button('Search'));
  await results([makeRow(1)]);
  queryInput().blur();
  await click(button('New search'));
  assert.equal(document.activeElement, queryInput());
  assert.equal(queryInput().value, '');
  assert.equal(container.querySelector('.row'), null);
  assert.equal(container.querySelector('.chips'), null);
});

test('Escape clears a result filter before stopping a running search', async () => {
  await click(button('Search'));
  const id = lastSearch().id;
  await act(async () => {
    receiveUpdate({ payload: { id, event: { type: 'batch', rows: [makeRow(1)], scanned: 1, source: 'scan' } } });
  });
  const filter = container.querySelector('[aria-label="Filter results"]');
  await change(filter, 'file-1');
  await press(filter, 'Escape');
  assert.equal(filter.value, '');
  assert.equal(calls.some(c => c.command === 'cancel'), false);
  await press(filter, 'Escape');
  assert.equal(calls.at(-1).command, 'cancel');
});

test('results reveal on double-click and details remain beside the list', async () => {
  await click(button('Search'));
  await results([makeRow(1)]);
  const row = container.querySelector('.row');
  await click(row);
  assert.equal(container.querySelector('.details').parentElement, container.querySelector('.listing').parentElement);
  assert.ok(container.querySelector('.results > .details'));
  await act(async () => row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })));
  assert.equal(calls.at(-1).path, '/sample/file-1.pdf');
  revealError = 'Cannot reveal file';
  await click(button('Reveal in folder'));
  assert.match(container.querySelector('footer').textContent, /Cannot reveal file/);
  await click(container.querySelector('[aria-label="Close details"]'));
  assert.equal(container.querySelector('.details'), null);
});

test('date editing preserves local time and a cleared date blocks an incomplete search', async () => {
  const originalTZ = process.env.TZ;
  try {
    for (const zone of ['Europe/Istanbul', 'America/New_York']) {
      process.env.TZ = zone;
      if (!container.querySelector('.rules')) await click(button('Rules (0)'));
      if (!container.querySelector('.rule')) await click(button('Add rule'));
      await change(container.querySelector('[aria-label="Attribute"]'), 'modified');
      for (const local of ['2026-07-07T10:00', '2026-12-07T10:00']) {
        const input = container.querySelector('[aria-label="Date"]');
        await change(input, local);
        assert.equal(input.value, local, zone);
        await click(button('Search'));
        assert.equal(Number(lastSearch().query.rules[0].value), new Date(local).getTime());
        await results([]);
      }
      const input = container.querySelector('[aria-label="Date"]');
      await change(input, '');
      assert.equal(input.value, '');
      const count = searches().length;
      await click(button('Search'));
      assert.equal(searches().length, count);
      assert.match(container.querySelector('footer').textContent, /rule 1/i);
    }
  } finally {
    if (originalTZ === undefined) delete process.env.TZ;
    else process.env.TZ = originalTZ;
  }
});

test('a new search resets the virtualized viewport to its first results', async () => {
  await click(button('Search'));
  await results(Array.from({ length: 100 }, (_, i) => makeRow(i)));
  const scroll = container.querySelector('.scroll');
  await act(async () => {
    scroll.scrollTop = 54 * 60;
    scroll.dispatchEvent(new Event('scroll', { bubbles: true }));
  });
  assert.doesNotMatch(container.querySelector('.row').textContent, /file-000/);
  await click(button('Search'));
  await results([makeRow(0)]);
  assert.equal(scroll.scrollTop, 0);
  assert.match(container.querySelector('.row').textContent, /file-000/);
});

const appearanceKey = 'myfind-appearance';
const appearance = () => document.documentElement.dataset;
const appearanceSelect = name => container.querySelector('dialog select[aria-label="' + name + '"]');
const currentLook = () => container.querySelector('.sample-title span').textContent;

test('appearance previews preserve the current search, selection and theme until applied or dismissed', async () => {
  await change(queryInput(), 'report');
  await click(button('Search'));
  await results([makeRow(1), makeRow(2)]);
  await click(container.querySelector('.row'));
  await press(window, ',', { metaKey: true });
  assert.equal(button('Classic').getAttribute('aria-pressed'), 'true');
  await click(button('Dark'));
  await click(button('Minimal'));
  assert.equal(currentLook(), 'Minimal');
  assert.equal(appearance().scheme, 'dark');
  assert.equal(appearance().toolbar, 'icons');
  assert.equal(appearance().dividers, 'hide');
  assert.equal(container.querySelector('.row.selected').style.height, '38px');
  assert.equal(localStorage.getItem(appearanceKey), null);
  await click(button('Cancel'));
  assert.equal(appearance().theme, 'system');
  assert.equal(appearance().toolbar, 'labels');
  assert.equal(container.querySelector('.row.selected').style.height, '54px');
  assert.equal(queryInput().value, 'report');
  assert.equal(searches().length, 1);
  await click(button('Appearance settings'));
  await click(button('Comfortable'));
  assert.equal(currentLook(), 'Comfortable');
  assert.equal(appearance().accent, 'calico');
  assert.equal(appearance().buttons, 'soft');
  assert.equal(container.querySelector('.row.selected').style.height, '60px');
  await act(async () => container.querySelector('dialog').dispatchEvent(new Event('cancel')));
  assert.equal(container.querySelector('dialog'), null);
  assert.equal(appearance().accent, 'indigo');
  assert.equal(localStorage.getItem(appearanceKey), null);
});

test('custom appearance persists across launches, stays in sync with compact rows and resets on request', async () => {
  await press(window, ',', { ctrlKey: true });
  for (const name of ['Light', 'Plum', 'Outline']) await click(button(name));
  for (const [label, value] of [['Button shape', 'pill'], ['Toolbar', 'icons'], ['Text size', 'extra'],
    ['Result spacing', 'compact'], ['Row dividers', 'hide']]) await change(appearanceSelect(label), value);
  assert.equal(currentLook(), 'Custom');
  await click(button('Apply'));
  const custom = { theme: 'light', accent: 'plum', buttons: 'outline', corners: 'pill', toolbar: 'icons',
    text: 'extra', density: 'compact', dividers: 'hide' };
  assert.deepEqual(JSON.parse(localStorage.getItem(appearanceKey)), custom);
  assert.equal(localStorage.getItem('myfind-compact'), 'true');
  await unmount();
  await mount();
  for (const [key, value] of Object.entries(custom)) assert.equal(appearance()[key], value);
  await click(button('Search'));
  await results([makeRow(1)]);
  assert.equal(container.querySelector('.row').style.height, '46px');
  await click(button('Compact rows'));
  assert.equal(container.querySelector('.row').style.height, '66px');
  assert.deepEqual(JSON.parse(localStorage.getItem(appearanceKey)), { ...custom, density: 'comfortable' });
  await click(button('Appearance settings'));
  assert.equal(appearanceSelect('Result spacing').value, 'comfortable');
  await click(button('Restore defaults'));
  assert.equal(currentLook(), 'Classic');
  await click(button('Close', container.querySelector('dialog')));
  assert.equal(appearance().accent, 'plum');
  await click(button('Appearance settings'));
  await click(button('Restore defaults'));
  await click(button('Apply'));
  assert.equal(appearance().theme, 'system');
  assert.equal(appearance().text, 'default');
  assert.equal(appearance().accent, 'indigo');
  assert.equal(localStorage.getItem('myfind-compact'), 'false');
});

test('legacy compact preference survives upgrades and invalid appearance values are ignored', async () => {
  await unmount();
  localStorage.setItem('myfind-compact', 'true');
  localStorage.setItem(appearanceKey, '{');
  await mount();
  assert.equal(appearance().density, 'compact');
  await unmount();
  localStorage.setItem(appearanceKey, JSON.stringify({ accent: 'ocean', theme: 'constructor', text: 'huge',
    dividers: false, toolbar: ['icons'], density: 'comfortable', arbitrary: 'bad' }));
  await mount();
  assert.equal(appearance().density, 'comfortable');
  assert.equal(appearance().accent, 'ocean');
  assert.equal(appearance().theme, 'system');
  assert.equal(appearance().text, 'default');
  assert.equal(appearance().dividers, 'show');
  assert.equal(appearance().toolbar, 'labels');
  assert.equal(appearance().arbitrary, undefined);
});

test('system theme tracks OS changes and unsubscribes during a manual override', async () => {
  await unmount();
  const original = window.matchMedia;
  const media = new window.EventTarget();
  media.matches = true;
  window.matchMedia = () => media;
  try {
    await mount();
    assert.equal(appearance().scheme, 'dark');
    media.matches = false;
    media.dispatchEvent(new Event('change'));
    assert.equal(appearance().scheme, 'light');
    await click(button('Appearance settings'));
    await click(button('Dark'));
    media.dispatchEvent(new Event('change'));
    assert.equal(appearance().scheme, 'dark');
    await click(button('Cancel'));
    assert.equal(appearance().scheme, 'light');
  } finally { window.matchMedia = original; }
});
test('content previews show literal text, support navigation and never leak excerpts into CSV', async () => {
  const previews = [
    { before: '<img src="x"> ', hit: 'İstanbul', after: ' report', location: 'Page 3' },
    { before: 'Another ', hit: 'İSTANBUL', after: ' document', location: 'Page 7' },
  ];
  await change(container.querySelector('[aria-label="Search scope"]'), 'content');
  await change(queryInput(), 'İstanbul');
  await press(queryInput(), 'Enter');
  nextExcerpts = { previews: [...previews, ...[8, 9, 10].map(n => ({ ...previews[0], location: 'Page ' + n }))],
    match_count: 7 };
  await results([{ ...makeRow(1), previews: [previews[0]], match_count: 7 }, makeRow(2)]);
  const row = container.querySelector('.row');
  assert.equal(row.querySelector('.inline-preview mark').textContent, 'İstanbul');
  await click(row);
  const details = container.querySelector('.details');
  assert.equal(button('Matches', details).getAttribute('aria-selected'), 'true');
  assert.equal(details.querySelector('.match-excerpt img'), null);
  assert.equal(details.querySelector('.match-excerpt').textContent, '<img src="x"> İstanbul report');
  assert.match(details.textContent, /7 matches/);
  assert.equal(button('Previous match').disabled, true);
  await click(button('Next match'));
  assert.equal(details.querySelector('.preview-location').textContent, 'Page 7');
  assert.equal(details.querySelector('mark').textContent, 'İSTANBUL');
  assert.equal(button('Next match').disabled, false);
  assert.equal(details.querySelectorAll('.match-list mark').length, 5);
  await click(button('Copy excerpt'));
  assert.deepEqual(calls.at(-1), { command: 'copy', text: 'Another İSTANBUL document' });
  await press(button('Matches', details), 'ArrowRight');
  assert.equal(button('Details', details).getAttribute('aria-selected'), 'true');
  await click(button('Export'));
  assert.deepEqual(calls.at(-1).args.rows, [makeRow(1), makeRow(2)]);
  await click(button('Compact rows'));
  assert.equal(container.querySelector('.inline-preview'), null);
  await click(button('Matches', details));
  assert.equal(details.querySelector('mark').textContent, 'İSTANBUL');
  await click(container.querySelectorAll('.row')[1]);
  assert.equal(container.querySelector('.match-preview'), null);
  assert.equal(container.querySelector('.details [role="tablist"]'), null);
});
test('Content quick filters replace incompatible formats while keeping the literal phrase', async () => {
  await change(container.querySelector('[aria-label="Search scope"]'), 'content');
  assert.match(container.textContent, /Search inside documents/);
  await change(queryInput(), 'research');
  await click(container.querySelector('.preset.docx'));
  await click(container.querySelector('.preset.text'));
  await click(container.querySelector('.preset.csv'));
  await press(queryInput(), 'Enter');
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'content', op: 'contains', value: 'research' },
    { field: 'extension', op: 'equals_any', value: 'csv, tsv' },
  ]);
});

test('indexing is opt-in by folder and OCR is only sent on content queries', async () => {
  assert.equal(container.querySelector('.document-options').dataset.active, 'false');
  await change(queryScope(), 'content');
  await change(queryInput(), 'balance');
  await click(container.querySelector('.preset.sheets'));
  await click(container.querySelector('.document-options'));
  const index = container.querySelector('[aria-label="Local index"]');
  assert.equal(index.checked, false);
  await click(index);
  await click(container.querySelector('[aria-label="Selected folders"]'));
  await click(button('Use current folders'));
  await change(container.querySelector('[aria-label="OCR language"]'), 'tur');
  await click(button('Apply'));
  await change(searchMode(), 'thorough');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'thorough');
  assert.equal(lastSearch().query.local_index, true);
  assert.equal(lastSearch().query.ocr_language, 'tur');
  assert.equal(lastSearch().query.rules.at(-1).value, 'xlsx, xls, xlsm, ods');
  await results([]);
  await change(queryScope(), 'name');
  await click(button('Search'));
  assert.equal(lastSearch().query.local_index, undefined);
  assert.equal(lastSearch().query.ocr_language, undefined);
  await results([]);
  await change(queryScope(), 'content');
  await click(container.querySelector('.document-options'));
  await click(button('Clear entire index'));
  assert.equal(calls.some(c => c.command === 'clear_document_index'), false);
  await click(button('Confirm deletion for all folders'));
  assert.ok(calls.some(c => c.command === 'clear_document_index'));
  assert.equal(container.querySelector('[aria-label="Local index"]').checked, false);
  await click(button('Cancel'));
});

test('meaning is a local content operation with relevance ordering and editable rules', async () => {
  await change(queryScope(), 'meaning');
  await change(queryInput(), 'seyahat masrafları');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'content', op: 'semantic', value: 'seyahat masrafları' }]);
  assert.equal(lastSearch().query.local_index, undefined);
  await results([{ ...makeRow(1), similarity: 0.3 }, { ...makeRow(2), similarity: 0.85 }]);
  assert.ok(container.querySelector('.row').textContent.includes(makeRow(2).name));
  await click(button('Rules (1)'));
  assert.equal(ruleControl('Operator').value, 'semantic');
  await change(ruleControl('Operator'), 'contains');
  await click(button('Search'));
  assert.equal(lastSearch().query.rules[0].op, 'contains');
});

test('automatic indexing is opt-in, can be paused and removed by folder', async () => {
  await change(queryScope(), 'content');
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Local index"]'));
  const auto = container.querySelector('[aria-label="Update automatically"]');
  assert.equal(auto.checked, false);
  await click(auto);
  await click(button('Apply'));
  const actions = () => calls.filter(c => c.command === 'manage_index').map(c => c.args);
  assert.deepEqual(actions().at(-1), { watch: ['/sample'], refresh: [], forget: [],
    policy: { workers: 2, cache_mib: 4, storage_mib: 512, idle: false, folders: '', patterns: '', document_cache: { mode: 'off' } } });
  await click(button('Index and OCR settings'));
  await click(button('Pause'));
  assert.deepEqual(actions().at(-1).watch, []);
  await click(button('Refresh /sample'));
  assert.deepEqual(actions().at(-1).refresh, ['/sample']);
  await click(button('Remove from index /sample'));
  assert.deepEqual(actions().at(-1).forget, []);
  await click(button('Confirm removal'));
  assert.deepEqual(actions().at(-1).forget, ['/sample']);
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), []);
});

test('the full workspace is the default and sidebar changes preview, cancel, persist and reset independently', async () => {
  assert.equal(container.querySelector('aside'), null);
  await change(queryInput(), 'notes');
  await click(button('Search'));
  await results([makeRow(1)]);
  await click(container.querySelector('.row'));
  await click(button('Appearance settings'));
  await click(container.querySelector('.sidebar-choice input'));
  assert.ok(container.querySelector('#sidebar'));
  await click(button('Minimal'));
  assert.equal(container.querySelector('.sidebar-choice input').checked, true);
  await click(button('Cancel'));
  assert.equal(container.querySelector('aside'), null);
  assert.equal(localStorage.getItem('myfind-sidebar'), null);
  await enableSidebar();
  assert.equal(queryInput().value, 'notes');
  assert.ok(container.querySelector('.row.selected'));
  assert.equal(localStorage.getItem('myfind-sidebar'), 'true');
  await unmount();
  await mount();
  assert.ok(container.querySelector('aside'));
  await click(button('Appearance settings'));
  await click(button('Restore defaults'));
  assert.equal(container.querySelector('aside'), null);
  await click(button('Apply'));
  assert.equal(localStorage.getItem('myfind-sidebar'), 'false');
});

test('toolbar manages favorites, recent folders and removable chips without changing rules', async () => {
  locations = { home:'/sample', documents:'/sample/Documents', downloads:null, desktop:null,
    available:['/sample','/sample/Documents','/other/Documents'], volumes:[] };
  await change(queryInput(), 'report');
  await click(button('Favorite /sample'));
  const openLocations = () => click(container.querySelector('.scope'));
  await openLocations();
  await click(button('Also search /sample/Documents'));
  assert.equal(container.querySelectorAll('.folder-chip').length, 2);
  await click(button('Favorite /sample/Documents'));
  chosenFolders = ['/other/Documents','/sample'];
  await click(button('Add another folder…'));
  assert.deepEqual([...container.querySelectorAll('.folder-chip span')].map(e => e.textContent),
    ['sample','/sample/Documents','/other/Documents']);
  await click(button('Remove search folder /sample'));
  await openLocations();
  await click(button('Use all favorites'));
  await openLocations();
  await click(button('Remove favorite /sample'));
  await openLocations();
  await click(button('Clear'));
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-favorites')), ['/sample/Documents']);
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-recent')), []);
  assert.equal(searches().length, 0);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample','/sample/Documents']);
  assert.equal(lastSearch().query.rules[0].value, 'report');
});

test('saved searches menu supports keyboard dismissal and removal with the sidebar hidden', async () => {
  await unmount();
  localStorage.setItem('myfind-saved', JSON.stringify([{name:'Old photos', roots:['/images'], rules:[]}]));
  await mount();
  const toggle = container.querySelector('.saved-toggle');
  await press(toggle, 'ArrowDown');
  assert.equal(document.activeElement.textContent, 'Save search');
  await press(document.activeElement, 'Escape');
  assert.ok(document.activeElement === toggle);
  assert.equal(container.querySelector('.saved-menu'), null);
  await libraryAction('Remove saved search Old photos');
  assert.equal(document.activeElement, button('Cancel'));
  assert.equal(JSON.parse(localStorage.getItem('myfind-saved')).length, 1);
  await click(button('Delete search'));
  assert.deepEqual(JSON.parse(localStorage.getItem('myfind-saved')), []);
  assert.equal(searches().length, 0);
});

test('live search is opt-in, debounced, cancellable and never changes the full search mode', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const tick = n => act(async () => { t.mock.timers.tick(n); });
  const live = () => container.querySelector('[aria-label="Search as you type"]');
  const local = () => searchMode().querySelector('option[value="local"]');
  assert.equal(local().disabled, true);
  await click(button('Index and OCR settings'));
  assert.equal(live().value, '0');
  await change(live(), '400');
  await click(button('Apply'));
  await change(queryInput(), 'unindexed');
  await tick(500);
  assert.equal(searches().length, 0);
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Local index"]'));
  await click(button('Apply'));
  assert.equal(local().disabled, false);
  assert.deepEqual(calls.find(c => c.command === 'manage_index').args.refresh, ['/sample']);
  await change(queryInput(), 'ab');
  await tick(500);
  assert.equal(searches().length, 0);
  await change(queryInput(), 'abc');
  await tick(300);
  await change(queryInput(), 'abcd');
  await tick(399);
  assert.equal(searches().length, 0);
  await tick(1);
  const first = lastSearch();
  assert.equal(first.query.mode, 'local');
  assert.equal(first.query.local_index, true);
  assert.equal(first.query.result_limit, 100);
  await change(queryInput(), 'abcde');
  assert.equal(calls.find(c => c.command === 'cancel').args.id, first.id);
  await tick(400);
  await press(queryInput(), 'Enter');
  assert.equal(lastSearch().query.mode, 'hybrid');
  assert.ok(lastSearch().query.result_limit > 100);
  await act(async () => { batch([makeRow(1)], 1, first.id); finish(1, false, first.id); });
  await results([]);
  assert.equal(container.querySelector('.row'), null);
  await change(searchMode(), 'local');
  await change(queryInput(), 'abcxyz');
  await press(queryInput(), 'Enter');
  await results([]);
  await tick(500);
  assert.equal(lastSearch().query.mode, 'local');
  assert.equal(searches().length, 4);
  assert.match(container.textContent, /Local snapshot only/);
});

test('index controls persist across launches and require confirmation for rebuilding', async () => {
  const actions = () => calls.filter(c => c.command === 'manage_index').map(c => c.args);
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Local index"]'));
  const selects = container.querySelectorAll('.index-options select');
  await change(selects[0], '1');
  await change(selects[1], '2');
  await change(container.querySelector('[aria-label="Index storage budget"]'), '256');
  await change(container.querySelector('[placeholder="build, node_modules"]'), 'build');
  await click(container.querySelector('.index-options input[type="checkbox"]'));
  await click(button('Apply'));
  assert.deepEqual(actions()[0].policy, { workers: 1, cache_mib: 2, storage_mib: 256, idle: true, folders: 'build', patterns: '', document_cache: { mode: 'off' } });
  await unmount();
  await mount();
  await click(button('Index and OCR settings'));
  assert.equal(container.querySelector('.index-options select').value, '1');
  await click(button('Rebuild /sample'));
  assert.equal(actions().length, 1);
  await click(button('Confirm rebuild'));
  assert.deepEqual(actions()[1], { watch: [], refresh: ['/sample'], forget: ['/sample'], policy: actions()[0].policy });
  await click(button('Cancel'));
  await change(queryInput(), 'hello');
  await press(queryInput(), 'Enter');
  assert.deepEqual(lastSearch().query.policy, actions()[0].policy);
});

test('expression scope and manual text rules preserve explicit operators and quoted terms', async () => {
  const text = '("annual review" OR audit) AND NOT draft';
  await change(queryScope(), 'expression');
  assert.match(container.textContent, /NEAR\/10/);
  await change(queryInput(), text);
  await click(button('Rules (1)'));
  assert.equal(ruleControl('Operator').value, 'expression');
  await click(button('Add rule'));
  assert.equal(ruleControl('Attribute', 2).value, 'content');
  await change(ruleControl('Value', 2), 'audit NEAR/5 tax');
  await press(queryInput(), 'Enter');
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'content', op: 'expression', value: text },
    { field: 'content', op: 'expression', value: 'audit NEAR/5 tax' },
  ]);
});

test('search within results sends only visible paths, isolates the draft and restores even after no matches', async () => {
  await change(queryInput(), 'PDFs');
  await press(queryInput(), 'Enter');
  await results([makeRow(1), makeRow(2)]);
  await change(container.querySelector('[aria-label="Filter results"]'), '002');
  await click(button('Search within results'));
  await change(container.querySelector('[aria-label="Refinement scope"]'), 'expression');
  await change(container.querySelector('[aria-label="Refinement query"]'), 'invoice NEAR/4 tax');
  await click(button('Search results'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'content', op: 'expression', value: 'invoice NEAR/4 tax' }]);
  assert.deepEqual(lastSearch().query.within, [makeRow(2).path]);
  assert.equal(lastSearch().query.mode, 'thorough');
  await results([]);
  assert.equal(queryInput().value, 'PDFs');
  await click(button('Back to results'));
  assert.equal(container.querySelector('[aria-label="Filter results"]').value, '002');
  assert.equal(container.querySelectorAll('.row').length, 1);
  await click(button('Clear result filter'));
  assert.equal(container.querySelectorAll('.row').length, 2);
  await press(queryInput(), 'Enter');
  assert.equal(lastSearch().query.within, undefined);
});

test('single-excerpt rows expand only for a stable selection in Matches after search completes', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const advance = () => act(async () => t.mock.timers.tick(150));
  const requests = () => calls.filter(c => c.command === 'match_page');
  const snippet = n => ({ before: '', hit: 'tax', after: ' period', location: 'Page ' + n });
  const row = id => ({ ...makeRow(id), previews: [snippet(1)], match_count: 7 });
  await change(queryScope(), 'content');
  await change(queryInput(), 'tax');
  await press(queryInput(), 'Enter');
  await act(async () => batch([row(1), row(2)]));
  await click(container.querySelector('.row'));
  await advance();
  assert.equal(requests().length, 0);
  assert.ok(button('Next match').disabled);
  assert.equal(container.querySelector('.match-excerpt mark').textContent, 'tax');
  await act(async () => finish(2));
  await click(container.querySelectorAll('.row')[1]);
  await click(button('Details', container.querySelector('.details')));
  await advance();
  assert.equal(requests().length, 0);
  nextExcerpts = { previews: [1,2,3,4,5].map(snippet), match_count: 7, page_hits: {1: 0, 6: 5, 7: 6} };
  await click(button('Matches', container.querySelector('.details')));
  await advance();
  assert.equal(requests().length, 1);
  assert.equal(requests()[0].args.offset, 0);
  assert.deepEqual(requests()[0].args.file, makeRow(2));
  assert.equal(container.querySelectorAll('.match-list mark').length, 5);
  await click(button('Next match'));
  await click(button('Previous match'));
  assert.equal(container.querySelectorAll('.match-list mark').length, 5);
  nextExcerpts = { previews: [6,7].map(snippet), match_count: 7, page_hits: {1: 0, 6: 5, 7: 6} };
  await change(container.querySelector('[aria-label="Jump to matching location"]'), '6');
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 7');
  await click(button('Previous match'));
  nextExcerpts = { previews: [1,2,3,4,5].map(snippet), match_count: 7 };
  await click(button('Previous match'));
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 5');
  assert.deepEqual(requests().map(c => c.args.offset), [0, 5, 0]);
});

test('early paging requests the right offset and discards replies for a previous selection', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const snippet = n => ({ before: '', hit: 'tax', after: '', location: 'Page ' + n });
  await change(queryScope(), 'content');
  await change(queryInput(), 'tax');
  await press(queryInput(), 'Enter');
  await results([{ ...makeRow(1), previews: [snippet(1)], match_count: 6 },
    { ...makeRow(2), previews: [snippet(3)], match_count: 1 }]);
  await click(container.querySelector('.row'));
  let resolve;
  nextExcerpts = new Promise(r => { resolve = r; });
  await click(button('Next page of matches'));
  assert.equal(calls.at(-1).args.offset, 5);
  await click(container.querySelectorAll('.row')[1]);
  await act(async () => resolve({ previews: [snippet(6)], match_count: 6 }));
  await act(async () => t.mock.timers.tick(200));
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 3');
  assert.equal(calls.filter(c => c.command === 'match_page').length, 1);
});

test('a changed match count leaves the initial excerpt in place without repeatedly fetching', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const first = { before: '', hit: 'tax', after: ' report', location: 'Page 1' };
  await change(queryScope(), 'content');
  await change(queryInput(), 'tax');
  await press(queryInput(), 'Enter');
  await results([{ ...makeRow(1), previews: [first], match_count: 2 }]);
  nextExcerpts = { match_count: 1, previews: [{ ...first, after: ' changed' }] };
  await click(container.querySelector('.row'));
  await act(async () => t.mock.timers.tick(200));
  assert.match(container.querySelector('.match-preview [role="alert"]').textContent, /Matches changed/);
  assert.equal(container.querySelector('.match-excerpt').textContent, 'tax report');
  await act(async () => t.mock.timers.tick(1000));
  assert.equal(calls.filter(c => c.command === 'match_page').length, 1);
});

test('the matches panel loads another page only on request and uses the completed criteria', async () => {
  const snippet = n => ({ before: 'before ', hit: 'tax', after: ' period', location: 'Page ' + n });
  await change(queryScope(), 'content');
  await change(queryInput(), 'tax');
  await press(queryInput(), 'Enter');
  await results([{ ...makeRow(2), previews: [1,2,3,4,5].map(snippet), match_count: 7 }]);
  await click(container.querySelector('.row'));
  await change(queryInput(), 'edited');
  assert.equal(calls.filter(c => c.command === 'match_page').length, 0);
  nextExcerpts = { previews: [6,7].map(snippet), match_count: 7, page_hits: {1: 0, 6: 5, 7: 6} };
  await click(button('Next page of matches'));
  const { query, file, offset } = calls.find(c => c.command === 'match_page').args;
  assert.equal(query.rules[0].value, 'tax');
  assert.equal(offset, 5);
  assert.deepEqual(file, makeRow(2));
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 6');
  await change(container.querySelector('[aria-label="Jump to matching location"]'), '6');
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 7');
  assert.equal(button('Next match').disabled, true);
  await click(button('Previous page of matches'));
  assert.equal(container.querySelector('.details .preview-location').textContent, 'Page 1');
  assert.equal(calls.filter(c => c.command === 'match_page').length, 1);
});

test('Smart turns a topic and time period into visible editable rules with relevance sorting', async () => {
  await change(queryScope(), 'smart');
  const text = 'Documents related to information security audits conducted in Germany during the last two years.';
  await change(queryInput(), text);
  await click(button('Rules (2)'));
  assert.equal(ruleControl('Operator').value, 'smart');
  await click(button('Search'));
  const { query } = lastSearch();
  assert.deepEqual(query.rules[0], { field: 'content', op: 'smart', value: 'information security audits conducted in Germany' });
  const [start, end] = query.rules[1].value.split(',').map(Number);
  assert.equal(query.rules[1].op, 'within');
  assert.equal(new Date(end).getFullYear() - new Date(start).getFullYear(), 2);
  await results([{ ...makeRow(1), similarity: .6 }, { ...makeRow(2), similarity: .93 }]);
  assert.ok(container.querySelector('.row').textContent.includes(makeRow(2).name));
  assert.equal(queryInput().value, text);
});

test('Find related uses only source metadata and restores the original selection and view', async () => {
  await change(queryInput(), 'PDFs');
  await press(queryInput(), 'Enter');
  await results([{...makeRow(1), previews:[{location:'Page 2', before:'', hit:'private', after:''}], match_count:1, similarity:.5}, makeRow(2)]);
  await change(container.querySelector('[aria-label="Filter results"]'), '001');
  await click(container.querySelector('.row'));
  await click(button('Find related documents'));
  const {query} = lastSearch();
  assert.deepEqual(query.related, makeRow(1));
  assert.equal(query.mode, 'thorough');
  assert.equal(query.within, undefined);
  assert.deepEqual(query.rules, []);
  assert.deepEqual(query.roots, ['/sample']);
  assert.ok(!JSON.stringify(query).includes('private'));
  await results([{...makeRow(3), similarity:.48},{...makeRow(4), similar_text:true, similarity:.95}]);
  assert.ok(container.querySelector('.row').textContent.includes(makeRow(4).name));
  await click(button('Similar text (1)'));
  assert.equal(container.querySelectorAll('.row').length,1);
  await click(button('Export'));
  assert.deepEqual(calls.findLast(c => c.command === 'export_csv').args.rows.map(row=>row.path),[makeRow(4).path]);
  await click(button('Back to results'));
  assert.equal(container.querySelector('[aria-label="Filter results"]').value, '001');
  assert.equal(container.querySelector('.details h3').textContent, makeRow(1).name);
  assert.equal(queryInput().value,'PDFs');
  assert.equal(searches().length, 2);
});

test('offline model selection is saved separately from the index resource policy', async () => {
  await click(button('Index and OCR settings'));
  const select = () => container.querySelector('[aria-label="Offline model"]');
  assert.equal(select().value, 'auto');
  assert.equal(select().querySelector('option[value="precision"]').disabled, true);
  chosenFolders = '/sample/verified.tappmodel';
  await click(button('Import model…'));
  assert.equal(select().value, 'precision');
  await click(button('Apply'));
  await unmount();
  await mount();
  await change(queryScope(), 'smart');
  await change(queryInput(), 'travel expenses');
  await click(button('Search'));
  assert.equal(lastSearch().query.model, 'precision');
  assert.equal(lastSearch().query.policy, undefined);
  assert.equal(calls.filter(c => c.command === 'manage_index').length,0);
});

const exploreButton = name => button(name, container.querySelector('.explore'));
const requests = () => calls.filter(c => c.command === 'discover').map(c => c.args);
const report = parts => ({
  answers: [], documents: [], comparison: null, groups: [], checked: 1, warning_count: 0, warnings: [], ...parts,
});
async function openExplore(rows, index = 0) {
  await change(queryInput(), 'PDFs');
  await press(queryInput(), 'Enter');
  await results(rows);
  await click(container.querySelectorAll('.row')[index]);
  await click(button('Explore files'));
}

test('Explore keeps questions and citations out of saved searches and sends just selected file metadata', async () => {
  const citation = { file: 0, text: 'Payment is due tomorrow.', location: 'Page 5' };
  nextReport = report({ answers: [citation] });
  await openExplore([makeRow(1), { ...makeRow(2), previews: [{ before:'',hit:'private',after:'',location:'Page 5' }] }], 1);
  assert.equal(requests().length, 0);
  await click(exploreButton('Ask'));
  assert.ok(exploreButton('Ask question').disabled);
  await change(container.querySelector('[aria-label="Your question"]'), 'What about payment?');
  await click(exploreButton('Ask question'));
  const [request] = requests();
  assert.equal(request.operation, 'ask');
  assert.equal(request.question, 'What about payment?');
  assert.deepEqual(request.files, [{ path: makeRow(2).path, size: 12, modified: 1000 }]);
  assert.deepEqual(request.query.rules, []);
  assert.deepEqual(request.query.roots, ['/sample']);
  assert.doesNotMatch(JSON.stringify(request), /private/);
  assert.match(container.querySelector('.quote').textContent, /file-002\.pdf · Page 5/);
  await click(exploreButton('Copy citation from file-002.pdf · Page 5'));
  assert.equal(calls.find(c => c.command === 'copy').text, 'Payment is due tomorrow.\n/sample/file-2.pdf · Page 5');
  await click(container.querySelector('.citation button'));
  assert.deepEqual(calls.find(c => c.command === 'open_item').args, {path: makeRow(2).path});
  assert.doesNotMatch(JSON.stringify(localStorage), /What about payment|Payment is due/);
  await click(exploreButton('Close'));
  assert.equal(searches().length, 1);
  assert.ok(container.querySelector('.row.selected').textContent.includes('file-002'));
});

test('Explore handles missing text, ordered comparisons and exact copies without mutating results', async () => {
  await openExplore([makeRow(1), makeRow(2), {...makeRow(3), kind:'folder'}, {...makeRow(4), kind:'symlink'}]);
  assert.equal(container.querySelectorAll('.explore-files label').length, 2);
  nextReport = report({ checked: 0, warnings: [[0, 'Missing text']], warning_count: 1 });
  await click(exploreButton('Summarize'));
  assert.match(container.querySelector('.explore-warnings').textContent, /file-001.pdf — Missing text/);
  await click(exploreButton('Compare'));
  assert.ok(exploreButton('Compare files').disabled);
  await click(exploreButton('Select all (2)'));
  await click(exploreButton('Swap versions'));
  nextReport = report({checked: 2, comparison: { added: 0, removed: 0, changed: 1, truncated: false,
    changes: [[{file:0,text:'Total 53 units by Friday',location:'Line 2'}, {file:1,text:'Total 85 units by Monday',location:'Line 5'}]] }});
  await click(exploreButton('Compare files'));
  assert.deepEqual(requests().at(-1).files.map(f => f.path), [makeRow(2).path, makeRow(1).path]);
  assert.equal(container.querySelectorAll('.diff .quote').length, 2);
  assert.deepEqual([...container.querySelectorAll('.diff mark')].map(e => e.textContent), ['53','Friday','85','Monday']);
  await click(exploreButton('Duplicates'));
  assert.ok(!container.querySelector('.diff'));
  await click(container.querySelector('.explore-controls input[type=checkbox]'));
  nextReport = report({checked: 2, groups: [{kind:'exact', files:[0,1], score:1}]});
  await click(exploreButton('Find exact copies'));
  assert.equal(requests().at(-1).operation, 'exact');
  assert.match(container.querySelector('.copies').textContent, /Exact copies/);
  await click(exploreButton('Close'));
  assert.equal(container.querySelectorAll('.row').length, 4);
});

test('Explore bounds the file picker and discards late results after stopping or closing', async () => {
  let resolve;
  nextReport = new Promise(r => { resolve = r; });
  await openExplore(Array.from({length:1200}, (_, i) => makeRow(i)));
  assert.equal(container.querySelectorAll('.explore-files label').length, 50);
  await click(exploreButton('Select first 12'));
  await click(exploreButton('Summarize'));
  const [request] = requests();
  assert.equal(request.files.length, 12);
  await act(async () => discoveryProgress({payload:[request.id, 4, 12]}));
  assert.match(container.querySelector('.explore-output').textContent, /4 of 12/);
  await click(exploreButton('Stop'));
  assert.equal(calls.filter(c => c.command === 'cancel').at(-1).args.id, request.id);
  await act(async () => resolve(report({answers:[{file:0, text:'stale', location:'line 1'}]})));
  assert.doesNotMatch(container.textContent, /stale/);
  nextReport = new Promise(r => { resolve = r; });
  await click(exploreButton('Summarize'));
  await click(exploreButton('Close'));
  assert.equal(calls.filter(c => c.command === 'cancel').at(-1).args.id, requests().at(-1).id);
  await act(async () => resolve(report({})));
  assert.equal(container.querySelector('.explore'), null);
});

test('Smart detects a conflicting empty extension then searches the full year using only file metadata', async () => {
  await change(queryScope(), 'smart');
  const text = 'show me pdf files which were created in 2024 and size is greated than 1 MB';
  await change(queryInput(), text);
  await click(button('Rules (4)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute', 5), 'extension');
  assert.equal(ruleControl('Value', 5).placeholder, 'No extension');
  await press(queryInput(), 'Enter');
  assert.equal(searches().length, 0);
  assert.match(container.querySelector('footer').textContent, /Rule 5 requires no extension/);
  await click(button('Remove rule', container.querySelector('[aria-label="Rule 5"]')));
  await press(queryInput(), 'Enter');
  const { query } = lastSearch();
  assert.equal(query.any, false);
  assert.equal(query.mode, 'hybrid');
  assert.deepEqual(query.rules, [
    { field: 'extension', op: 'equals', value: 'pdf' },
    { field: 'size', op: 'greater', value: '1000000' },
    { field: 'created', op: 'after', value: String(new Date(2024, 0, 1).getTime() - 1) },
    { field: 'created', op: 'before', value: String(new Date(2025, 0, 1).getTime()) },
  ]);
  assert.equal(queryInput().value, text);
  await results([]);
  assert.doesNotMatch(container.querySelector('.empty-state').textContent, /OCR/);
});

test('Match any still supports a PDF or an extensionless item', async () => {
  await change(queryScope(), 'smart');
  await change(queryInput(), 'PDFs');
  await click(button('Rules (1)'));
  await click(button('Add rule'));
  await change(ruleControl('Attribute', 2), 'extension');
  await change(container.querySelector('[aria-label="Match rules"]'), 'any');
  await press(queryInput(), 'Enter');
  assert.equal(lastSearch().query.any, true);
  assert.deepEqual(lastSearch().query.rules, [
    { field: 'extension', op: 'equals', value: 'pdf' },
    { field: 'extension', op: 'equals', value: '' },
  ]);
});

test('the desktop workspace keeps the native title bar, close, minimize and zoom controls enabled', () => {
  const { windows } = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url))).app;
  assert.ok(windows.length);
  for (const workspace of windows) {
    assert.ok(workspace.title?.trim());
    for (const key of ['decorations', 'closable', 'minimizable', 'maximizable', 'resizable']) {
      assert.equal(workspace[key], true, workspace.title + ' needs ' + key);
    }
    assert.notEqual(workspace.hiddenTitle, true);
  }
});

async function nativeCancel(dialog) {
  // Browsers dispatch cancel for Escape. jsdom has no native keyboard handling for <dialog>.
  const event = new Event('cancel', { cancelable: true });
  await act(async () => dialog.dispatchEvent(event));
  return event.defaultPrevented;
}

test('every modal has a title, accessible X, safe initial focus and explicit task actions', async () => {
  await change(queryInput(), 'PDF files');
  await saveFilter('Invoices');
  await libraryAction('Save search');
  await change(container.querySelector('dialog input'), 'Reports');
  await click(button('Save'));
  await click(button('Search'));
  await results([makeRow(1)]);
  await click(container.querySelector('.row'));
  const snapshot = () => JSON.stringify([localStorage, queryInput().value, searches().length,
    container.querySelector('.row.selected')?.title, container.querySelector('.chips')?.textContent]);
  const direct = name => async () => { button(name).focus(); await click(button(name)); };
  const library = name => () => libraryAction(name);
  for (const [title, open, actions, focus] of [
    ['Appearance', direct('Appearance settings'), ['Cancel', 'Apply']],
    ['Index & OCR', direct('Index and OCR settings'), ['Cancel', 'Apply']],
    ['Save search', library('Save search'), ['Cancel', 'Save'], 'input'],
    ['Save as filter', direct('Save as filter'), ['Cancel', 'Save'], 'input'],
    ['Apply “Invoices”', library('Invoices'), ['Cancel', 'Replace rules', 'Add to rules']],
    ['Delete custom filter?', library('Remove filter Invoices'), ['Cancel', 'Delete filter'], 'Cancel'],
    ['Delete saved search?', library('Remove saved search Reports'), ['Cancel', 'Delete search'], 'Cancel'],
    ['Search within results', direct('Search within results'), ['Cancel', 'Search results'], 'input'],
    ['Explore files', direct('Explore files'), ['Summarize']],
  ]) {
    for (const dismiss of ['Close', 'Escape', ...actions.filter(name => name === 'Cancel')]) {
      const before = snapshot();
      await open();
      const modal = container.querySelector('dialog[open]');
      assert.ok(modal, title);
      assert.equal(document.getElementById(modal.getAttribute('aria-labelledby')).textContent, title);
      const close = button('Close', modal);
      assert.ok(close.querySelector('svg') && !close.disabled);
      assert.equal(close.type, 'button');
      assert.ok(modal.contains(document.activeElement), title);
      for (const label of actions) button(label, modal);
      if (focus === 'Cancel') assert.equal(document.activeElement, button('Cancel', modal));
      if (focus === 'input') {
        assert.equal(document.activeElement, modal.querySelector('input'));
        await change(document.activeElement, 'changed draft');
      }
      if (title === 'Appearance') await click(button('Dark', modal));
      if (title === 'Index & OCR') await click(modal.querySelector('[aria-label="Local index"]'));
      if (dismiss === 'Escape') await nativeCancel(modal);
      else await click(button(dismiss, modal));
      assert.ok(!modal.isConnected, title + ' ' + dismiss);
      assert.equal(snapshot(), before, title + ' changed the workspace on ' + dismiss);
      assert.ok(document.activeElement !== document.body, title + ' lost focus');
    }
  }
});

test('Index & OCR prevents a second commit or late dismissal, and failed Apply can be retried', async () => {
  let fail;
  indexRequest = new Promise((_, reject) => { fail = reject; });
  await click(button('Index and OCR settings'));
  const modal = container.querySelector('dialog[open]');
  const toggle = modal.querySelector('[aria-label="Local index"]');
  await click(toggle);
  await change(modal.querySelector('[aria-label="Search as you type"]'), '400');
  button('Apply', modal).focus();
  await click(button('Apply'));
  assert.equal(modal.getAttribute('aria-busy'), 'true');
  assert.ok(toggle.matches(':disabled'));
  for (const name of ['Apply', 'Cancel', 'Close']) {
    assert.ok(button(name, modal).disabled);
    await click(button(name, modal));
  }
  assert.ok(await nativeCancel(modal));
  assert.ok(modal.isConnected);
  assert.equal(calls.filter(c => c.command === 'manage_index').length, 1);
  await act(async () => fail(Error('Folder is unavailable')));
  assert.match(modal.querySelector('[role=alert]').textContent, /Folder is unavailable/);
  assert.equal(localStorage.getItem('tapp-performance'), null);
  assert.equal(localStorage.getItem('tapp-index-folders'), null);
  assert.ok(toggle.checked && !button('Apply', modal).disabled && !button('Close', modal).disabled);
  assert.equal(document.activeElement, button('Apply', modal));
  indexRequest = undefined;
  await click(button('Apply', modal));
  assert.ok(!modal.isConnected);
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), ['/sample']);
  assert.equal(JSON.parse(localStorage.getItem('tapp-performance')).live, 400);
});

test('unrelated Index & OCR changes preserve partial indexing and mixed folder watches', async () => {
  for (const indexed of [['/a'], ['/a', '/b']]) {
    await unmount();
    // Each case starts with its own pre-2.2.2 preferences.
    localStorage.removeItem('tapp-document-cache');
    localStorage.setItem('myfind-roots', JSON.stringify(['/a', '/b']));
    localStorage.setItem('tapp-index-folders', JSON.stringify(indexed));
    localStorage.setItem('tapp-watch-folders', JSON.stringify(['/a']));
    await mount();
    const updates = () => calls.filter(c => c.command === 'manage_index').length;
    const startup = updates();
    await click(button('Index and OCR settings'));
    assert.equal(container.querySelector('[aria-label="Cached folders"]').children.length, indexed.length);
    assert.equal(container.querySelector('[aria-label="Update automatically"]').indeterminate, indexed.length > 1);
    await change(container.querySelector('[aria-label="OCR language"]'), 'tur');
    await click(button('Apply'));
    assert.equal(updates(), startup);
    assert.deepEqual(JSON.parse(localStorage.getItem('tapp-watch-folders')), ['/a']);
    assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), indexed);
  }
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Update automatically"]'));
  await click(button('Apply'));
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-watch-folders')), ['/a', '/b']);
});

test('index deletion, removal and rebuild offer a safe choice before any change', async () => {
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Local index"]'));
  await click(button('Apply'));
  await click(button('Index and OCR settings'));
  const count = calls.length;
  for (const name of ['Rebuild /sample', 'Remove from index /sample', 'Clear entire index']) {
    const trigger = button(name);
    await click(trigger);
    assert.equal(document.activeElement, button('Keep index'));
    assert.ok(trigger.matches(':disabled'));
    await click(button('Keep index'));
    assert.equal(document.activeElement, trigger);
  }
  assert.ok(!calls.slice(count).some(c => ['manage_index', 'clear_document_index'].includes(c.command)));
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), ['/sample']);
});

test('performance presets preserve disk budget, exclusions, model, opt-ins and custom values', async () => {
  await unmount();
  const saved = { storage_mib: 2048, folders: 'Vendor', patterns: '*.tmp', model: 'compact' };
  localStorage.setItem('tapp-performance', JSON.stringify(saved));
  await mount();
  await click(button('Index and OCR settings'));
  const live = () => container.querySelector('[aria-label="Search as you type"]');
  assert.equal(button('Balanced').getAttribute('aria-pressed'), 'true');
  await click(button('Performance'));
  assert.equal(live().value, '0');
  await change(live(), '400');
  assert.match(container.textContent, /Custom settings/);
  for (const [name, workers, cache, delay] of [['Balanced', 2, 4, 400], ['Eco', 1, 2, 800], ['Performance', 4, 8, 200]]) {
    await click(button(name));
    assert.equal(button(name).getAttribute('aria-pressed'), 'true');
    assert.equal(+live().value, delay);
    assert.deepEqual([...container.querySelectorAll('.index-options select')].map(s => +s.value), [workers, cache]);
    assert.equal(container.querySelector('[aria-label="Index storage budget"]').value, '2048');
  }
  await click(button('Cancel'));
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-performance')), saved);
  await click(button('Index and OCR settings'));
  await click(button('Performance'));
  await click(button('Apply'));
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-performance')), {
    ...saved, workers: 4, cache_mib: 8, live: 0, continuous: true, idle: false, statistics: false,
    exclude_system: false, documents_only: false, excluded_paths: [],
  });
  await change(queryInput(), 'test');
  await click(button('Search'));
  assert.equal(lastSearch().query.policy.continuous, true);
  assert.equal('statistics' in lastSearch().query.policy, false);
  await results([]);
  assert.equal(calls.some(c => c.command === 'process_memory'), false);
});

test('search statistics sample memory on completion only and clear on a new search', async () => {
  await click(button('Index and OCR settings'));
  await click(container.querySelector('[aria-label="Show search statistics"]'));
  await click(button('Apply'));
  await change(queryInput(), 'test');
  await click(button('Search'));
  const samples = () => calls.filter(c => c.command === 'process_memory').length;
  assert.equal(samples(), 0);
  await results([makeRow(1)]);
  assert.equal(samples(), 1);
  assert.match(container.querySelector('.search-statistics').textContent, /100 ms · 1 checked · 0 reused · 20.*native memory/);
  await click(button('Search'));
  assert.equal(container.querySelector('.search-statistics'), null);
  assert.equal(samples(), 1);
});

test('restart recovers only opted-in incomplete manual indexes and avoids duplicate watches', async () => {
  await unmount();
  localStorage.setItem('tapp-index-folders', JSON.stringify(['/sample', '/watch', '/done']));
  localStorage.setItem('tapp-watch-folders', JSON.stringify(['/watch', '/removed']));
  indexState = { interrupted: ['/sample', '/watch', '/removed'], ready: ['/done'], documents: 2, bytes: 4096 };
  await mount();
  assert.deepEqual(calls.filter(c => c.command === 'manage_index').map(c => c.args),
    [{ refresh: ['/sample'], watch: ['/watch'], forget: [],
      policy: { workers: 2, cache_mib: 4, storage_mib: 512, idle: false, folders: '', patterns: '',
        document_cache: { mode: 'folders', folders: ['/sample', '/watch', '/done'] } } }]);
  await click(button('Index and OCR settings'));
  await click(button('Cancel'));
  assert.equal(calls.filter(c => c.command === 'manage_index').length, 1);
});

test('global storage remains visible outside indexed roots and links to management', async () => {
  await unmount();
  localStorage.setItem('tapp-performance', JSON.stringify({ storage_mib: 2048 }));
  localStorage.setItem('tapp-index-folders', JSON.stringify(['/manual', '/watch']));
  localStorage.setItem('tapp-watch-folders', JSON.stringify(['/watch']));
  indexState = { bytes: 1536 * 1024 * 1024, documents: 123, entries: 200, ready: ['/watch', '/manual'], interrupted: [] };
  Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
  try {
    await mount();
    const indicator = container.querySelector('.index-health');
    assert.match(indicator.textContent, /Index ready · 1.5 GiB \/ 2 GiB/);
    await click(indicator);
    assert.equal(container.querySelector('[role=meter]').getAttribute('aria-valuenow'), '75');
    assert.match(container.textContent, /75% used · 512 MiB remaining/);
    const last = () => calls.filter(c => c.command === 'manage_index').at(-1).args;
    await click(button('Refresh all'));
    assert.deepEqual(last(), { watch: ['/watch'], refresh: ['/manual'], forget: [], policy: last().policy });
    const budget = container.querySelector('[aria-label="Index storage budget"]');
    await change(budget, '4096');
    assert.ok(button('Refresh all').disabled);
    assert.match(container.textContent, /Apply to raise the limit/);
    assert.equal(last().policy.storage_mib, 2048);
    await click(button('Apply'));
    assert.deepEqual(last().refresh, ['/manual']);
    assert.deepEqual(last().watch, ['/watch']);
    assert.equal(last().policy.storage_mib, 4096);
    assert.match(container.querySelector('.index-health').textContent, /1.5 GiB \/ 4 GiB/);
    assert.equal(JSON.parse(localStorage.getItem('tapp-performance')).storage_mib, 4096);
  } finally { delete document.visibilityState; }
});

test('the 8 GiB index limit persists, refreshes existing folders and keeps the same memory settings', async () => {
  const budget = () => container.querySelector('[aria-label="Index storage budget"]');
  const resources = () => [...container.querySelectorAll('.index-options select')].map(s => +s.value);
  const saved = () => JSON.parse(localStorage.getItem('tapp-performance'));
  await click(button('Index and OCR settings'));
  assert.equal(budget().value, '512');
  assert.deepEqual([...budget().options].slice(-2).map(o => [o.value, o.textContent]),
    [['4096', '4 GiB'], ['8192', '8 GiB']]);
  assert.deepEqual(resources(), [2, 4]);
  await click(container.querySelector('[aria-label="Local index"]'));
  await change(budget(), '4096');
  await click(button('Apply'));
  const previous = saved();
  assert.equal(previous.storage_mib, 4096);
  await unmount();
  await mount();
  await click(button('Index and OCR settings'));
  assert.equal(budget().value, '4096');
  await change(budget(), '8192');
  await click(button('Apply'));
  assert.deepEqual(saved(), { ...previous, storage_mib: 8192 });
  const { refresh, policy } = calls.filter(c => c.command === 'manage_index').at(-1).args;
  assert.deepEqual(refresh, ['/sample']);
  assert.equal(policy.storage_mib, 8192);
  await unmount();
  indexState = { bytes: 6 * 1024 ** 3, documents: 3, entries: 4, ready: ['/sample'], interrupted: [] };
  await mount();
  await click(button('Index and OCR settings'));
  assert.equal(budget().value, '8192');
  assert.deepEqual(resources(), [2, 4]);
  assert.match(container.textContent, /6 GiB of 8 GiB used/);
  assert.match(container.textContent, /75% used · 2 GiB remaining/);
});

test('a retained index over budget shows its actual size and confirms before clearing', async () => {
  indexState = { bytes: 768 * 1024 * 1024, documents: 8, entries: 10, ready: [], interrupted: [] };
  await click(button('Index and OCR settings'));
  assert.equal(container.querySelector('[role=meter]').getAttribute('aria-valuenow'), '100');
  assert.match(container.textContent, /150% used · 256 MiB over budget/);
  assert.ok(button('Refresh all').disabled);
  await click(button('Clear entire index'));
  await click(button('Keep index'));
  assert.ok(!calls.some(c => c.command === 'clear_document_index'));
  await click(button('Clear entire index'));
  indexState = { ...indexState, bytes: 0, documents: 0, entries: 0 };
  await click(button('Confirm deletion for all folders'));
  assert.equal(calls.filter(c => c.command === 'clear_document_index').length, 1);
  assert.match(container.textContent, /0 MiB of 512 MiB used/);
});

test('free SQLite pages remain part of the file size and appear separately as reusable space', async () => {
  await unmount();
  const MiB = 1024 ** 2;
  indexState = { bytes: 512 * MiB, reusable_bytes: 128 * MiB, documents: 7, ready: [], interrupted: [] };
  Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
  try {
    await mount();
    const indicator = container.querySelector('.index-health');
    assert.match(indicator.textContent, /512 MiB \/ 512 MiB/);
    const description = '512 MiB of 512 MiB used on disk · 128 MiB reusable inside the index';
    assert.ok(indicator.title.includes(description));
    await click(indicator);
    const meter = container.querySelector('[role=meter]');
    assert.equal(meter.getAttribute('aria-valuenow'), '100');
    assert.equal(meter.getAttribute('aria-valuetext'), description);
    assert.match(container.textContent, /100% used · Budget reached/);
    assert.match(container.textContent, /128 MiB reusable inside the index/);
    await click(button('Cancel'));
    indexState.reusable_bytes = 0;
    await click(indicator);
    assert.doesNotMatch(container.querySelector('.index-storage').textContent, /reusable/);
  } finally { delete document.visibilityState; }
});

test('ranking previews replace one another, never duplicate the final set, and expire on Stop', async () => {
  await click(button('Search'));
  const id = lastSearch().id;
  const preview = async n => act(async () => receiveUpdate({ payload: { id, event: {
    type: 'batch', rows: [], scanned: 50, source: 'ranking matches',
    provisional: [{ ...makeRow(n), similarity: 0.87 }],
  } } }));
  await preview(1);
  assert.match(container.querySelector('.ranking-preview').textContent, /Best matches so far.*file-001.pdf.*87%/);
  assert.equal(container.querySelector('.resultsbar'), null);
  await preview(2);
  assert.equal(container.querySelectorAll('.ranking-preview li').length, 1);
  assert.equal(container.querySelector('.ranking-preview li').title, '/sample/file-2.pdf');
  await act(async () => { batch([makeRow(2)]); finish(1, true); });
  assert.equal(container.querySelector('.ranking-preview'), null);
  assert.equal(container.querySelectorAll('.row').length, 1);
  await click(button('Export'));
  assert.deepEqual(calls.at(-1).args.rows.map(row => row.path), ['/sample/file-2.pdf']);
  await click(button('Search'));
  await preview(3);
  assert.equal(container.querySelector('.ranking-preview'), null);
});

test('opt-in live statistics stop sampling as soon as the search ends', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.getter(document, 'visibilityState', () => 'visible');
  await unmount();
  localStorage.setItem('tapp-performance', JSON.stringify({ statistics: true }));
  await mount();
  await click(button('Search'));
  const samples = () => calls.filter(c => c.command === 'process_memory').length;
  await act(async () => { batch([], 127); t.mock.timers.tick(1000); });
  assert.equal(samples(), 1);
  assert.match(container.querySelector('.search-statistics').textContent, /127 checked.*native memory.*Balanced/);
  await results([]);
  assert.equal(samples(), 2);
  await act(async () => t.mock.timers.tick(3000));
  assert.equal(samples(), 2);
});

const infoButton = () => button('Help and app information');
async function chooseInfo(title) {
  await click(infoButton());
  await click(button(title, container.querySelector('.info-menu')));
}
const openUpdates = () => chooseInfo('Check for Updates…');
const savedUpdates = () => JSON.parse(localStorage.getItem('tapp-app-updates'));
const updateChecks = () => calls.filter(call => call.command === 'check_for_updates');
const links = () => calls.filter(c => c.command === 'open_app_link' || c.command === 'open_update_page');
const autoCheckbox = () => container.querySelector('.update-auto input');
const settleTimer = () => act(async () => new Promise(resolve => window.setTimeout(resolve, 15)));
const closeInfo = () => click(button('Close', container.querySelector('dialog .dialog-actions')));
async function switchEdition(channel, platform, listing = true) {
  await unmount();
  updateInfo = { channel, platform, installed, listing };
  await mount();
}

test('About, What’s New and Help are offline and copy only the release identity', async () => {
  const { releases } = loadComponents(fileURLToPath(new URL('../src/components/appGuides.ts', import.meta.url)), {});
  assert.equal(releases[0].version, installed);
  await change(queryInput(), 'private query');
  await click(infoButton());
  assert.deepEqual([...container.querySelectorAll('.info-menu [role=menuitem]')].map(b => b.textContent.replace('F1', '')),
    ['Help & tutorials', 'What’s New', 'Check for Updates…', 'About Tapp Find']);
  await click(button('About Tapp Find'));
  const card = container.querySelector('dialog');
  assert.match(card.textContent, /File search/);
  assert.doesNotMatch(card.textContent, /Build|Rate on/);
  assert.equal(card.querySelectorAll('.info-action').length, 3);
  await click(button('Copy version'));
  assert.deepEqual(calls.at(-1), { command: 'copy', text: 'Tapp Find ' + installed });
  assert.equal(card.querySelector('[role=status]').textContent, 'Copied');
  await click(button('What’s New'));
  assert.equal(container.querySelectorAll('dialog').length, 1);
  assert.deepEqual([...container.querySelectorAll('.current-release h4')].map(h => h.textContent), ['New','Improved','Fixed']);
  assert.equal(container.querySelectorAll('.release-notes details:not([open])').length, releases.length - 1);
  assert.match(container.querySelector('.release-notes').textContent, /Optional daily checks/);
  assert.equal(savedUpdates().seenNotes, installed);
  await closeInfo();
  await press(queryInput(), 'F1');
  assert.ok(container.querySelector('dialog.info-help'));
  assert.ok(container.querySelectorAll('.info-help details').length > 4);
  await closeInfo();
  assert.equal(queryInput().value, 'private query');
  assert.equal(updateChecks().length, 0);
  assert.deepEqual(links(), []);
  assert.doesNotMatch(JSON.stringify(savedUpdates()), /private query/);
  await openUpdates();
  assert.equal(autoCheckbox().checked, false);
  assert.match(container.querySelector('dialog').textContent, /up to date/);
  assert.deepEqual(updateChecks(), [{ command: 'check_for_updates', args: undefined }]);
  assert.equal(savedUpdates().automatic, false);
  await closeInfo();
  assert.equal(queryInput().value, 'private query');
});

test('Escape from Help or About preserves a running search, its rules and its selection', async () => {
  const phrase = 'PDFs modified last month "file"';
  await change(queryInput(), phrase);
  await press(queryInput(), 'Enter');
  await act(async () => batch([makeRow(1), makeRow(2)]));
  const filter = container.querySelector('[aria-label="Filter results"]');
  await change(filter, '002');
  await click(container.querySelector('.row'));
  const rules = () => [...container.querySelectorAll('.rule-chip')].map(chip => chip.textContent);
  const before = rules();
  assert.equal(before.length, 3);
  for (const title of ['Help & tutorials', 'About Tapp Find']) {
    if (title === 'Help & tutorials') await press(queryInput(), 'F1');
    else await chooseInfo(title);
    const dialog = container.querySelector('dialog[open]');
    assert.equal(dialog.querySelector('h2').textContent, title);
    await press(dialog, 'Escape');
    await nativeCancel(dialog);
    assert.equal(queryInput().value, phrase);
    assert.deepEqual(rules(), before);
    assert.equal(filter.value, '002');
    assert.equal(container.querySelector('.row.selected').title, makeRow(2).path);
    assert.equal(calls.some(c => c.command === 'cancel'), false);
    assert.equal(searches().length, 1);
  }
  await act(async () => finish(2));
});

test('feedback and support open only on explicit activation and use fixed action names', async () => {
  for (const [edition, platform, feedback] of [
    ['github','macos','Star on GitHub'], ['store','windows','Rate on Microsoft Store'],
    ['apple','macos','Rate on the Mac App Store'],
  ]) {
    await switchEdition(edition, platform);
    calls.length = 0;
    await chooseInfo('About Tapp Find');
    assert.deepEqual(links(), []);
    for (const [label, target] of [[feedback, 'feedback'], ['Support','support'], ['Privacy','privacy']]) {
      await click(button(label));
      assert.deepEqual(calls.at(-1), { command:'open_app_link', args:{target} });
    }
    await click(button('What’s New'));
    assert.equal(container.querySelectorAll('.release-notes .info-action').length, 1);
    await click(button(feedback));
    assert.equal(links().length, 4);
    assert.equal(updateChecks().length, 0);
    await closeInfo();
  }
});

test('Apple builds never check independently and hide unpublished destinations', async () => {
  localStorage.setItem('tapp-app-updates', JSON.stringify({ ...updateInfo, automatic: true }));
  for (const listing of [false,true]) {
    await switchEdition('apple','macos',listing);
    await settleTimer();
    await chooseInfo('About Tapp Find');
    const card = container.querySelector('dialog');
    assert.doesNotMatch(card.textContent, /GitHub|Microsoft Store|Check for Updates|automatic/i);
    assert.equal(card.querySelectorAll('.info-action').length, listing ? 3 : 1);
    if (listing) {
      await click(button('Open Mac App Store'));
      assert.deepEqual(calls.at(-1), {command:'open_update_page',args:{version:null}});
    } else assert.deepEqual(links(), []);
    await click(button('What’s New'));
    assert.doesNotMatch(container.querySelector('.release-notes').textContent, /Optional daily checks/);
    assert.equal(updateChecks().length, 0);
    await closeInfo();
  }
});

test('opt-in, available notice and dismissal survive restarts and only the version is passed back', async () => {
  updateResponse = () => ({ ...updateInfo, available: true, version: '3.2.1', url: 'https://example.com' });
  await openUpdates();
  await click(autoCheckbox());
  await settleTimer();
  assert.equal(updateChecks().length, 1);
  assert.equal(savedUpdates().automatic, true);
  assert.match(container.querySelector('dialog').textContent, /3.2.1 is available/);
  assert.doesNotMatch(JSON.stringify(savedUpdates()), /example.com/);
  await closeInfo();
  await unmount();
  await mount();
  await settleTimer();
  assert.equal(updateChecks().length, 1);
  assert.equal(infoButton().title, 'Update available');
  assert.ok(infoButton().querySelector('.update-dot'));
  await chooseInfo('Dismiss update notice');
  assert.notEqual(infoButton().title, 'Update available');
  assert.equal(infoButton().querySelector('.update-dot'), null);
  assert.equal(updateChecks().length, 1);
  await openUpdates();
  await click(button('View release on GitHub'));
  assert.deepEqual(calls.at(-1), { command: 'open_update_page', args: { version: '3.2.1' } });
  await unmount();
  await mount();
  assert.notEqual(infoButton().title, 'Update available');
  await openUpdates();
  await click(autoCheckbox());
  assert.equal(savedUpdates().automatic, false);
});

test('closing or disabling during a check does not restart the request or re-enable checks', async () => {
  const request = Promise.withResolvers();
  updateResponse = () => request.promise;
  await openUpdates();
  await click(autoCheckbox());
  assert.ok(savedUpdates().lastAttempt > 0);
  assert.equal(button('Check again').disabled, true);
  await closeInfo();
  await openUpdates();
  assert.equal(button('Check again').disabled, true);
  await click(autoCheckbox());
  await closeInfo();
  await act(async () => request.resolve({ ...updateInfo, available: true, version: '3.0.1' }));
  assert.equal(savedUpdates().automatic, false);
  assert.notEqual(infoButton().title, 'Update available');
  assert.equal(updateChecks().length, 1);
});

test('automatic failures stay quiet, preserve focus and throttle across restarts, manual retry works', async () => {
  await unmount();
  updateInfo = { channel:'store', platform:'windows', installed, listing:true };
  localStorage.setItem('tapp-app-updates', JSON.stringify({ ...updateInfo, automatic: true }));
  updateResponse = () => { throw Error('The update check timed out.'); };
  await mount();
  queryInput().focus();
  await settleTimer();
  assert.equal(container.querySelector('dialog'), null);
  assert.equal(document.activeElement, queryInput());
  assert.equal(savedUpdates().failed, true);
  assert.equal(savedUpdates().lastCheck, 0);
  await unmount();
  await mount();
  await settleTimer();
  assert.equal(updateChecks().length, 1);
  await openUpdates();
  assert.match(container.querySelector('dialog').textContent, /timed out/);
  assert.doesNotMatch(container.querySelector('dialog').textContent, /GitHub|up to date/);
  updateResponse = () => ({ ...updateInfo, available: true, version: null });
  await click(button('Retry'));
  assert.match(container.querySelector('dialog').textContent, /An update is available/);
  assert.equal(savedUpdates().failed, false);
  await click(button('Open Microsoft Store'));
  assert.deepEqual(calls.at(-1), { command: 'open_update_page', args: { version: null } });
});

test('a malformed check cannot present a stale success as current', async () => {
  await openUpdates();
  assert.match(container.querySelector('dialog').textContent, /up to date/);
  updateResponse = () => ({ ...updateInfo, available: true, version: 'https://example.com' });
  await click(button('Check again'));
  assert.match(container.querySelector('dialog').textContent, /Couldn’t check/);
  assert.doesNotMatch(container.querySelector('dialog').textContent, /up to date|example.com/);
  await click(button('View GitHub releases'));
  assert.deepEqual(calls.at(-1), { command: 'open_update_page', args: { version: null } });
});

test('native Mac menu replaces information pages, preserves settings drafts and checks once', async () => {
  Object.defineProperty(navigator, 'platform', { value: 'MacIntel', configurable: true });
  const command = payload => act(async () => updateMenu({ payload }));
  try {
    await switchEdition('github', 'macos');
    await command('settings');
    await command('check-updates');
    await command('about');
    assert.ok(container.querySelector('.appearance-dialog'));
    await click(button('Cancel'));
    for (const page of ['help','about','whats-new']) {
      await command(page);
      assert.ok(container.querySelector('.info-' + page));
      assert.equal(container.querySelectorAll('dialog').length, 1);
    }
    assert.equal(updateChecks().length, 0);
    await command('check-updates');
    assert.equal(updateChecks().length, 1);
    assert.match(container.querySelector('dialog').textContent, /up to date/);
  } finally {
    delete navigator.platform;
  }
});

test('a temporary installation detection error requires identification before a manual retry', async () => {
  await unmount();
  updateInfo = Promise.reject(new Error('Identity unavailable'));
  await mount();
  await openUpdates();
  assert.match(container.querySelector('dialog').textContent, /Identity unavailable/);
  assert.equal(updateChecks().length, 0);
  assert.equal(autoCheckbox().disabled, true);
  updateInfo = { channel: 'store', installed, listing: true, platform: 'windows' };
  await click(button('Retry'));
  assert.equal(updateChecks().length, 1);
  assert.equal(savedUpdates().channel, 'store');
  assert.match(container.querySelector('dialog').textContent, /up to date/);
});

test('selected folders build filename and text caches independently of the current search', async () => {
  const radio = name => container.querySelector('[aria-label="' + name + '"]');
  const key = 'tapp-document-cache';
  const actions = () => calls.filter(c => c.command === 'manage_index');
  await click(button('Index and OCR settings'));
  assert.equal(radio('Disabled').checked, true);
  await click(radio('Selected folders'));
  assert.ok(button('Apply').disabled);
  chosenFolders = ['/sample/invoices', '/sample/invoices/', '/work'];
  await click(button('Add folders…'));
  assert.equal(radio('Cached folders').children.length, 2);
  await click(button('Remove cached folder /work'));
  assert.equal(radio('Local index'), null);
  assert.equal(radio('Update automatically').checked, false);
  await click(button('Apply'));
  const selection = { mode: 'folders', folders: ['/sample/invoices'] };
  assert.deepEqual(JSON.parse(localStorage.getItem(key)), selection);
  assert.deepEqual(actions().at(-1).args.policy.document_cache, selection);
  assert.deepEqual(actions().at(-1).args.refresh, selection.folders);
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), selection.folders);
  await unmount();
  await mount();
  await change(queryScope(), 'content');
  await change(queryInput(), 'invoice');
  await click(button('Search'));
  assert.equal(lastSearch().query.local_index, true);
  assert.deepEqual(lastSearch().query.policy.document_cache, selection);
  await results([]);
  chosenFolders = ['/sample/invoices2'];
  await chooseFolders();
  await click(button('Search'));
  assert.equal(lastSearch().query.local_index, undefined);
  await results([]);
  chosenFolders = ['/sample/invoices/2026'];
  await chooseFolders();
  assert.equal(searchMode().querySelector('[value="local"]').disabled, false);
  await change(searchMode(), 'local');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'local');
  assert.equal(lastSearch().query.local_index, true);
  await results([]);
});

test('Windows Local search requires matching folder case while Hybrid overlap and exclusions ignore case', async () => {
  await unmount();
  const folders = ['C:\\Work', '\\\\Host\\Share\\Reports'];
  localStorage.setItem('tapp-index-folders', JSON.stringify(folders));
  localStorage.setItem('tapp-performance', JSON.stringify({ excluded_paths: ['c:\\work\\PRIVATE'] }));
  await mount();
  await change(queryScope(), 'content');
  await change(queryInput(), 'invoice');
  const localDisabled = () => searchMode().querySelector('[value="local"]').disabled;
  chosenFolders = ['C:/Work/2026/', '\\\\Host\\Share\\Reports\\May'];
  await chooseFolders();
  assert.equal(localDisabled(), false);
  await change(searchMode(), 'local');
  for (const paths of [['C:\\work\\2026'], ['C:\\Work', '\\\\Host\\Share\\reports']]) {
    chosenFolders = paths;
    await chooseFolders();
    assert.equal(localDisabled(), true);
    assert.equal(searchMode().value, 'hybrid');
    await click(button('Search'));
    assert.equal(lastSearch().query.mode, 'hybrid');
    assert.equal(lastSearch().query.local_index, true);
    await results([]);
  }
  chosenFolders = ['C:\\Work\\Private\\Notes'];
  await chooseFolders();
  assert.equal(localDisabled(), true);
});

test('disabling cache asks before removing text, keeps watched filenames and allows direct search', async () => {
  await unmount();
  for (const key of ['tapp-index-folders', 'tapp-watch-folders']) localStorage.setItem(key, '["/sample"]');
  await mount();
  const actions = () => calls.filter(c => c.command === 'manage_index');
  await click(button('Index and OCR settings'));
  assert.ok(container.querySelector('[aria-label="Selected folders"]').checked);
  await click(container.querySelector('[aria-label="Disabled"]'));
  await click(button('Apply'));
  assert.match(container.textContent, /remove all cached text/);
  await click(button('Keep index'));
  assert.equal(actions().length, 1);
  await click(button('Apply'));
  await click(button('Apply and remove text'));
  assert.equal(actions().at(-1).args.pruneCache, true);
  assert.deepEqual(actions().at(-1).args.watch, ['/sample']);
  assert.deepEqual(actions().at(-1).args.policy.document_cache, { mode: 'off' });
  assert.equal(calls.some(c => c.command === 'clear_document_index'), false);
  await unmount();
  await mount();
  assert.equal(actions().at(-1).args.policy.document_cache.mode, 'off');
  await change(queryInput(), 'invoice');
  await change(searchMode(), 'local');
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'local');
  await results([]);
  await change(queryScope(), 'content');
  assert.equal(searchMode().value, 'hybrid');
  assert.ok(searchMode().querySelector('[value="local"]').disabled);
  await click(button('Search'));
  assert.equal(lastSearch().query.mode, 'hybrid');
  assert.equal(lastSearch().query.local_index, undefined);
  await results([]);
});

test('whole disk needs an explicit disk, respects Cancel and never schedules a whole-drive crawl', async () => {
  const choose = () => container.querySelector('[aria-label="Cache disk"]');
  locations = { volumes: [{name:'Main', path:'/', startup:true}, {name:'External', path:'/Volumes/USB', external:true}] };
  for (const action of ['Cancel', 'Apply']) {
    await click(button('Index and OCR settings'));
    await click(container.querySelector('[aria-label="Whole disk"]'));
    assert.ok(button('Apply').disabled);
    await change(choose(), '/');
    await click(button(action));
    if (action === 'Cancel') {
      assert.equal(localStorage.getItem('tapp-document-cache'), null);
      assert.equal(calls.some(c => c.command === 'manage_index'), false);
    }
  }
  const current = calls.filter(c => c.command === 'manage_index').at(-1).args;
  assert.deepEqual(current.policy.document_cache, { mode: 'disk', disk: '/' });
  assert.deepEqual([current.watch, current.refresh, current.forget], [[], [], []]);
  await unmount();
  await mount();
  await click(button('Index and OCR settings'));
  assert.equal(choose().value, '/');
  await change(choose(), '/Volumes/USB');
  await click(button('Apply'));
  await click(button('Keep index'));
  await click(button('Cancel'));
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-document-cache')), { mode: 'disk', disk: '/' });
});

test('compaction reports space reclaimed and does not reset folder preferences', async () => {
  indexState = { bytes: 512 * 1024 ** 2, entries: 200, documents: 10, running: false };
  await click(button('Index and OCR settings'));
  await click(button('Compact index'));
  assert.match(container.textContent, /Freed 128 MiB on disk/);
  assert.equal(calls.filter(c => c.command === 'compact_document_index').length, 1);
  assert.equal(calls.some(c => ['manage_index', 'clear_document_index'].includes(c.command)), false);
  await click(button('Cancel'));
});

test('shared exclusions persist, nested duplicates collapse and a narrower selection stops old watches', async () => {
  const field = label => container.querySelector('[aria-label="' + label + '"]');
  const actions = () => calls.filter(c => c.command === 'manage_index');
  await click(button('Index and OCR settings'));
  await click(field('Selected folders'));
  chosenFolders = ['/docs/old', '/docs', '/docs2'];
  await click(button('Add folders…'));
  chosenFolders = ['/docs/private', '/docs/private/2026', '/docs2/skip'];
  await click(button('Exclude folders…'));
  assert.equal(field('Excluded folders').children.length, 2);
  await click(button('Stop excluding /docs2/skip'));
  await click(field('Skip system files and folders'));
  await click(field('Supported documents only'));
  await click(field('Update automatically'));
  await click(button('Apply'));
  const first = actions().at(-1).args;
  assert.deepEqual(first.policy.document_cache.folders, ['/docs','/docs2']);
  assert.deepEqual(first.watch, first.policy.document_cache.folders);
  assert.deepEqual(first.refresh, []);
  assert.deepEqual(first.policy.excluded_paths, ['/docs/private']);
  assert.equal(first.policy.exclude_system, true);
  assert.equal(first.policy.documents_only, true);
  await unmount();
  await mount();
  assert.deepEqual(actions().at(-1).args.policy, first.policy);
  await click(button('Index and OCR settings'));
  assert.ok(field('Skip system files and folders').checked);
  assert.ok(field('Supported documents only').checked);
  await click(button('Remove cached folder /docs'));
  const before = actions().length;
  await click(button('Apply'));
  assert.equal(actions().length, before);
  await click(button('Apply and remove data'));
  const narrowed = actions().at(-1).args;
  assert.equal(narrowed.pruneCache, true);
  assert.deepEqual(narrowed.watch, ['/docs2']);
  assert.deepEqual(narrowed.policy.document_cache.folders, ['/docs2']);
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-index-folders')), ['/docs2']);
  assert.deepEqual(JSON.parse(localStorage.getItem('tapp-watch-folders')), ['/docs2']);
});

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
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const { createElement, act } = await import('react');
const { createRoot } = await import('react-dom/client');
const calls = [];
let receiveUpdate, revealError, chosenFolders, dialogError;
const { AppLayout } = loadComponents(fileURLToPath(new URL('../src/components/AppLayout.tsx', import.meta.url)), {
  '@tauri-apps/api/core': { invoke: async (command, args) => {
    calls.push({ command, args });
    if (command === 'home') return '/sample';
  } },
  '@tauri-apps/api/event': { listen: async (_name, listener) => {
    receiveUpdate = listener;
    return () => { receiveUpdate = undefined; };
  } },
  '@tauri-apps/plugin-dialog': { open: async () => { if (dialogError) throw Error(dialogError); return chosenFolders; }, save: async () => null },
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
beforeEach(async () => {
  localStorage.clear();
  calls.length = 0;
  revealError = undefined;
  chosenFolders = ['/sample'];
  dialogError = undefined;
  await mount();
});

test('search folders can be replaced, extended, removed and restored after restart', async () => {
  chosenFolders = ['/projects/one'];
  await click(button('Choose folder…'));
  chosenFolders = ['/projects/two', '/projects/one'];
  await click(button('Add another folder…'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/projects/one', '/projects/two']);
  await results([]);
  await click(container.querySelector('[aria-label="Remove search folder /projects/one"]'));
  await act(async () => root.unmount()); container.remove(); await mount();
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/projects/two']);
});

test('favorites stop at ten, deduplicate Windows paths, persist and choose a search root', async () => {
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
  await act(async () => root.unmount()); container.remove(); await mount();
  await click(button('Folder2'));
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['C:\\Projects\\Folder2']);
});

test('recent folders are unique, newest first, limited to ten and clearable', async () => {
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

test('cancelled and failed folder dialogs preserve the current search location', async () => {
  chosenFolders = null; await click(button('Choose folder…'));
  dialogError = 'Folder picker unavailable'; await click(button('Choose folder…'));
  assert.match(container.querySelector('footer').textContent, /Folder picker unavailable/);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample']);
});

test('invalid persisted folder data falls back without breaking startup', async () => {
  await act(async () => root.unmount()); container.remove();
  localStorage.setItem('myfind-roots', '{');
  localStorage.setItem('myfind-favorites', '{"invalid":true}');
  localStorage.setItem('myfind-recent', '[null,42,""]');
  await mount(); await click(button('Search'));
  assert.deepEqual(lastSearch().query.roots, ['/sample']);
});

test('result actions open, copy, favorite a containing folder and change scope', async () => {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async text => calls.push({ command: 'copy', text }) } });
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
  await act(async () => viewport.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true })));
  assert.match(container.querySelector('.details h3').textContent, /002/);
  await act(async () => viewport.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })));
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

test('fast searches report indexed coverage after changing search mode', async () => {
  await change(container.querySelector('[aria-label="Search mode"]'), 'fast');
  await click(button('Search')); await results([]);
  assert.match(container.querySelector('footer').textContent, /Indexed coverage only/);
});
afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
});
const button = name => {
  const found = [...container.querySelectorAll('button')].find(b => b.textContent.trim() === name);
  assert.ok(found, `Button missing: ${name}`);
  return found;
};
const queryInput = () => container.querySelector('.searchbox input');
async function click(element) {
  await act(async () => element.dispatchEvent(new MouseEvent('click', { bubbles: true })));
}
async function change(element, value) {
  await act(async () => {
    const prototype = element.tagName === 'SELECT' ? window.HTMLSelectElement.prototype : window.HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, value);
    element.dispatchEvent(new Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
  });
}
const lastSearch = () => calls.filter(c => c.command === 'search').at(-1).args;
async function importPack(pack) {
  const input = container.querySelector('input[type=file]');
  Object.defineProperty(input, 'files', { configurable: true, value: [{ text: async () => JSON.stringify(pack) }] });
  await act(async () => input.dispatchEvent(new Event('change', { bubbles: true })));
}
const italian = JSON.parse(readFileSync(new URL('../languages/it.json', import.meta.url), 'utf8'));
const makeRow = i => ({ name: `file-${String(i).padStart(3, '0')}.pdf`, path: `/sample/file-${i}.pdf`, extension: 'pdf', kind: 'file', size: 12, modified: 1000, created: 1000, accessed: 1000 });
async function results(rows) {
  await act(async () => {
    const id = lastSearch().id;
    receiveUpdate({ payload: { id, event: { type: 'batch', rows, scanned: rows.length, source: 'scan' } } });
    receiveUpdate({ payload: { id, event: { type: 'done', cancelled: false, count: rows.length, seconds: 0.1, skipped: 0, limited: false, warnings: [] } } });
  });
}

test('rules can be opened, added and collapsed before any query', async () => {
  await click(button('Rules (0)'));
  await click(button('Add rule'));
  assert.equal(container.querySelectorAll('.rule').length, 1);
  assert.ok(container.querySelector('header .rules'), 'Rule editor stays in the scrollable header');
  await change(container.querySelector('[aria-label="Value"]'), 'report');
  await click(button('Rules (1)'));
  assert.equal(container.querySelector('.rules'), null);
  assert.equal(container.querySelectorAll('.chips button').length, 1);
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'name', op: 'contains', value: 'report' }]);
});

test('editing or clearing an interpreted query replaces the previous search criteria', async () => {
  await change(queryInput(), 'PDF files');
  await click(button('Interpret'));
  await change(queryInput(), 'images');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, [{ field: 'extension', op: 'regex', value: '^(jpg|jpeg|png|gif|webp|heic|tiff|svg)$' }]);
  await results([]);
  await change(queryInput(), '');
  await click(button('Search'));
  assert.deepEqual(lastSearch().query.rules, []);
});

test('language packs import, parse and remain selectable after remount', async () => {
  await importPack(italian);
  assert.match(container.querySelector('footer').textContent, /Language pack imported/);
  assert.equal(container.querySelector('[aria-label="Search language"]').value, 'it');
  assert.equal(JSON.parse(localStorage.getItem('myfind-languages')).it.name, italian.name);
  await change(queryInput(), 'pdf');
  await click(button('Search'));
  assert.equal(lastSearch().query.rules[0].value, 'pdf');
  await act(async () => root.unmount());
  container.remove();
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
  for (const modifier of ['ctrlKey', 'metaKey']) {
    queryInput().blur();
    await act(async () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', [modifier]: true, bubbles: true, cancelable: true })));
    assert.equal(document.activeElement, queryInput());
  }
  queryInput().blur();
  await click(button('Search files'));
  assert.equal(document.activeElement, queryInput());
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

test('date editing preserves local time and accepts clearing the field', async () => {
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
      await click(button('Search'));
      assert.equal(lastSearch().query.rules[0].value, '');
      await results([]);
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

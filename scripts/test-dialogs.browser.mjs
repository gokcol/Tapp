// Optional browser smoke test. With Playwright and its browser installed:
// node scripts/test-dialogs.browser.mjs chromium  (or webkit)
// NODE_PATH can point to an external node_modules. BROWSER_PATH overrides the executable.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { build } from 'vite';

const require = createRequire(import.meta.url);
const engine = process.argv[2] ?? 'chromium';
const { minWidth: width, minHeight: height } = require('../src-tauri/tauri.conf.json').app.windows[0];
const { output } = await build({ logLevel: 'error', build: { write: false } });
const assets = new Map(output.map(asset => ['/' + asset.fileName, asset.code ?? asset.source]));
const types = { html: 'text/html', js: 'text/javascript', css: 'text/css', png: 'image/png' };

// Exercise the production frontend and real modal behavior, without Tauri or user files.
function mockDesktop() {
  localStorage.setItem('myfind-appearance', JSON.stringify({ text: 'extra' }));
  const callbacks = [];
  let receive;
  let failedOnce = false;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    transformCallback: callback => callbacks.push(callback) - 1,
    async invoke(cmd, args) {
      switch (cmd) {
        case 'home': return '/sample';
        case 'plugin:event|listen':
          if (args.event === 'search-update') receive = callbacks[args.handler];
          return args.handler;
        case 'document_tools': return { languages: ['eng'], pdf: true };
        case 'model_packs': return { compact: true, precision: true };
        case 'index_status': return { documents: 12, entries: 42, bytes: 384 * 1024 * 1024, ready: [], interrupted: [] };
        case 'manage_index':
          if (!failedOnce) {
            failedOnce = true;
            throw Error('Folder is unavailable');
          }
          return;
        case 'search': {
          const rows = [{ name: 'Sample.pdf', path: '/sample/Sample.pdf', kind: 'file',
            extension: 'pdf', size: 1000, created: 1, modified: 1, accessed: 1 }];
          const send = event => receive({ payload: { id: args.id, event } });
          send({ type: 'batch', rows, scanned: 1, source: 'scan' });
          send({ type: 'done', count: 1, seconds: 0, warnings: [] });
        }
      }
    },
  };
}

const browser = await require('playwright')[engine].launch({ executablePath: process.env.BROWSER_PATH });
try {
  const page = await browser.newPage({ viewport: { width, height }, colorScheme: 'light' });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.route('**/*', route => {
    const { pathname } = new URL(route.request().url());
    const body = assets.get(pathname);
    return body ? route.fulfill({ body, contentType: types[pathname.split('.').at(-1)] }) : route.abort();
  });
  await page.addInitScript(mockDesktop);
  await page.goto('https://tapp.test/index.html');
  const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
  const dialog = page.locator('dialog[open]');
  const query = page.getByLabel('Search query', { exact: true });
  const focused = locator => locator.evaluate(el => el === document.activeElement);
  const state = () => page.evaluate(() => ({
    storage: { ...localStorage },
    scheme: document.documentElement.dataset.scheme,
    query: document.querySelector('[aria-label="Search query"]').value,
  }));
  const library = 'Saved searches';

  async function check(title, trigger, actions, { edit, fromLibrary, initialFocus } = {}) {
    const opener = button(fromLibrary ? library : trigger);
    const snapshot = await state();
    const exits = actions.includes('Cancel') ? ['Escape', 'Close', 'Cancel'] : ['Escape', 'Close'];
    for (const dismiss of exits) {
      if (fromLibrary) await opener.press('Enter');
      await button(trigger).press('Enter');
      await page.getByRole('dialog', { name: title, exact: true }).waitFor();
      assert.ok(await dialog.evaluate(el => el.matches(':modal') && el.contains(document.activeElement)), title + ' focus');
      if (initialFocus) assert.ok(await focused(initialFocus), title + ' initial focus');
      await edit?.();
      // A control can be visible to Playwright but actually clipped or under a sticky footer.
      for (const label of ['Close', ...actions]) {
        const visible = await button(label, dialog).evaluate(el => {
          const r = el.getBoundingClientRect();
          const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
          return el.contains(hit) && r.top >= 0 && r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
        });
        assert.ok(visible, title + ' obscured ' + label);
      }
      if (dismiss === 'Escape') await page.keyboard.press('Escape');
      else await button(dismiss, dialog).click();
      await dialog.waitFor({ state: 'detached' });
      assert.ok(await focused(opener), title + ' lost focus after ' + dismiss);
      assert.deepEqual(await state(), snapshot, title + ' applied changes on ' + dismiss);
    }
    console.log('PASS', engine, width + 'x' + height, title);
  }

  await query.waitFor();
  assert.equal(await page.locator('html').getAttribute('data-text'), 'extra');
  await check('Appearance', 'Appearance settings', ['Cancel', 'Apply'], {
    edit: () => button('Dark', dialog).click(),
  });
  await check('Index & OCR', 'Index and OCR settings', ['Cancel', 'Apply'], {
    edit: async () => {
      await dialog.getByLabel('Local index', { exact: true }).check();
      await dialog.locator('.index-options summary').click();
      await dialog.getByLabel('Exclude folder names').fill('node_modules');
      const scrolled = await dialog.locator('.document-scroll').evaluate(el => {
        el.scrollTop = el.scrollHeight;
        return el.scrollTop > 0;
      });
      assert.ok(scrolled, 'The test must exercise a long settings form');
    },
  });

  // Stored data remains manageable even with no active index folders.
  const usage = page.locator('.index-health');
  await usage.click();
  assert.match(await usage.textContent(), /384 MiB \/ 512 MiB/);
  assert.equal(await dialog.getByRole('meter').getAttribute('aria-valuenow'), '75');
  await dialog.getByLabel('Index storage budget').selectOption('4096');
  assert.ok(await button('Refresh all', dialog).isDisabled());
  await button('Cancel', dialog).click();
  await dialog.waitFor({ state: 'detached' });
  assert.ok(await focused(usage));
  assert.match(await usage.textContent(), /512 MiB/);
  console.log('PASS', engine, 'Index usage and budget cancellation');

  // These actions take effect immediately. Inspect the safe route without
  // deleting anything, including when the form has been scrolled.
  const index = button('Index and OCR settings');
  await index.press('Enter');
  const clear = button('Clear entire index', dialog);
  await clear.click();
  const keep = button('Keep index', dialog);
  assert.ok(await focused(keep));
  assert.ok(await button('Confirm deletion for all folders', dialog).isVisible());
  await keep.press('Enter');
  assert.ok(await focused(clear));
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'detached' });
  assert.ok(await focused(index));
  console.log('PASS', engine, 'Keep index');

  await query.fill('PDF files');
  const enter = (name, text) => {
    const field = dialog.getByLabel(name);
    return { initialFocus: field, edit: () => field.fill(text) };
  };
  await check('Save search', 'Save search', ['Cancel', 'Save'], { fromLibrary: true, ...enter('Search name', 'Reports') });
  await button(library).click();
  await button('Save search').click();
  await dialog.getByLabel('Search name').fill('Reports');
  await button('Save', dialog).click();

  await check('Save as filter', 'Save as filter', ['Cancel', 'Save'], enter('Filter name', 'Invoices'));
  await button('Save as filter').click();
  await dialog.getByLabel('Filter name').fill('Invoices');
  await button('Save', dialog).click();
  await check('Apply “Invoices”', 'Invoices', ['Cancel', 'Replace rules', 'Add to rules'], { fromLibrary: true });
  const confirmation = { fromLibrary: true, initialFocus: button('Cancel', dialog) };
  await check('Delete custom filter?', 'Remove filter Invoices', ['Cancel', 'Delete filter'], confirmation);
  await check('Delete saved search?', 'Remove saved search Reports', ['Cancel', 'Delete search'], confirmation);

  await query.press('Enter');
  const row = page.locator('.row').first();
  await row.click();
  await check('Search within results', 'Search within results', ['Cancel', 'Search results'],
    enter('Refinement query', 'receipt'));
  await check('Explore files', 'Explore files', ['Summarize']);

  const menu = page.getByRole('menu', { name: 'File actions' });
  const items = menu.getByRole('menuitem');
  for (const exit of ['Escape', 'Tab']) {
    await row.press('Shift+F10');
    await menu.waitFor();
    assert.ok(await focused(items.first()));
    await page.keyboard.press('ArrowDown');
    assert.ok(await focused(items.nth(1)));
    await page.keyboard.press('End');
    assert.ok(await focused(items.last()));
    await page.keyboard.press(exit);
    await menu.waitFor({ state: 'detached' });
    if (exit === 'Escape') assert.ok(await focused(row));
  }
  console.log('PASS', engine, 'File actions');

  await index.press('Enter');
  const enabled = dialog.getByLabel('Local index', { exact: true });
  await enabled.check();
  const apply = button('Apply', dialog);
  await apply.press('Enter');
  await dialog.getByRole('alert').filter({ hasText: 'Folder is unavailable' }).waitFor();
  assert.ok(await enabled.isChecked());
  assert.ok(await focused(apply), 'A failed save should return focus to Apply');
  await page.keyboard.press('Enter');
  await dialog.waitFor({ state: 'detached' });
  assert.ok(await focused(index));
  await index.press('Enter');
  assert.ok(await enabled.isChecked());
  await button('Cancel', dialog).click();
  console.log('PASS', engine, 'Retry Apply');
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}

// Optional browser smoke test. With Playwright and its browser installed:
// node scripts/test-dialogs.browser.mjs chromium  (or webkit)
// NODE_PATH can point to an external node_modules. BROWSER_PATH overrides the executable.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { build } from 'vite';

const require = createRequire(import.meta.url);
const engine = process.argv[2] ?? 'chromium';
const { app, version } = require('../src-tauri/tauri.conf.json');
const { minWidth: width, minHeight: height } = app.windows[0];
const { output } = await build({ logLevel: 'error', build: { write: false } });
const assets = new Map(output.map(asset => ['/' + asset.fileName, asset.code ?? asset.source]));
const types = { html: 'text/html', js: 'text/javascript', css: 'text/css', png: 'image/png' };

// Exercise the production frontend and real modal behavior, without Tauri or user files.
function mockDesktop(installed) {
  localStorage.setItem('myfind-appearance', JSON.stringify({ text: 'extra' }));
  const info = { installed, channel: 'github' };
  window.updateChecks = 0;
  const callbacks = [];
  let failedOnce = false;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    unregisterCallback: () => {},
    transformCallback: callback => callbacks.push(callback) - 1,
    async invoke(cmd, args) {
      switch (cmd) {
        case 'home': return '/sample';
        case 'update_info': return info;
        case 'check_for_updates':
          window.updateChecks++;
          return { ...info, available: false, version: null };
        case 'plugin:event|listen':
          return args.handler;
        case 'document_tools': return { languages: ['eng'], pdf: true };
        case 'model_packs': return { compact: true, precision: true };
        case 'search_locations': return { volumes: [{ name: 'Main', path: '/', startup: true }] };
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
          const send = message => args.results.onmessage(message);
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
    const { origin, pathname } = new URL(route.request().url());
    if (origin !== 'https://tapp.test') {
      errors.push('Unexpected external request to ' + origin);
      return route.abort();
    }
    const body = assets.get(pathname);
    return body ? route.fulfill({ body, contentType: types[pathname.split('.').at(-1)] }) : route.abort();
  });
  await page.addInitScript(mockDesktop, version);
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

  // A control can be visible to Playwright but actually clipped or under a sticky footer.
  async function visibleControl(locator, label) {
    const visible = await locator.evaluate(el => {
      const r = el.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return el.contains(hit) && r.top >= 0 && r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
    });
    assert.ok(visible, 'Obscured control: ' + label);
  }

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
      for (const label of ['Close', ...actions]) {
        await visibleControl(button(label, dialog), title + ' ' + label);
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
  const updates = button('App updates and What’s New');
  await visibleControl(updates, 'App updates and What’s New');
  for (const exit of ['Escape', 'Close', 'Done']) {
    await updates.press('Enter');
    await page.getByRole('dialog', { name: 'Tapp Find', exact: true }).waitFor();
    assert.ok(await dialog.evaluate(el => el.matches(':modal') && el.contains(document.activeElement)));
    for (const label of ['Close', 'Done', 'What’s New', 'Updates']) {
      await visibleControl(button(label, dialog), label);
    }
    await button('What’s New', dialog).click();
    assert.equal(await button('What’s New', dialog).getAttribute('aria-pressed'), 'true');
    assert.ok((await dialog.innerText()).includes(version));
    assert.equal(await page.evaluate(() => window.updateChecks), 0, 'Reading notes triggered an update check');
    if (exit !== 'Escape') {
      await button('Updates', dialog).click();
      assert.equal(await button('Updates', dialog).getAttribute('aria-pressed'), 'true');
      const automatic = dialog.getByRole('checkbox', { name: 'Automatically check for updates', exact: true });
      assert.equal(await automatic.isChecked(), false);
      const manual = button('Check for Updates', dialog);
      await visibleControl(manual, 'Check for Updates');
      assert.equal(await page.evaluate(() => window.updateChecks), 0);
      if (exit === 'Done') {
        await manual.click();
        await dialog.getByText('Tapp Find is up to date').waitFor();
        assert.equal(await page.evaluate(() => window.updateChecks), 1);
        assert.equal(await automatic.isChecked(), false);
      }
    }
    if (exit === 'Escape') await page.keyboard.press('Escape');
    else {
      await visibleControl(button(exit, dialog), exit);
      await button(exit, dialog).click();
    }
    await dialog.waitFor({ state: 'detached' });
    assert.ok(await focused(updates), 'App updates lost focus after ' + exit);
  }
  console.log('PASS', engine, width + 'x' + height, 'App updates and offline notes');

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
  const chooseCache = name => dialog.getByRole('radio', { name, exact: true }).check();
  await chooseCache('Selected folders');
  assert.ok(await button('Apply', dialog).isDisabled());
  await button('Use current folders', dialog).click();
  await visibleControl(button('Remove cached folder /sample', dialog), 'Cache folder removal');
  await chooseCache('Whole disk');
  const disk = dialog.getByLabel('Cache disk');
  await disk.selectOption('/');
  await visibleControl(disk, 'Cache disk');
  await button('Apply', dialog).click();
  assert.ok(await focused(button('Keep index', dialog)));
  await visibleControl(button('Apply and remove text', dialog), 'Cache change confirmation');
  await button('Keep index', dialog).click();
  await chooseCache('Selected folders');
  assert.ok(await button('Remove cached folder /sample', dialog).isVisible());
  for (const label of ['Skip system files and folders', 'Supported documents only']) {
    const checkbox = dialog.getByLabel(label, { exact: true });
    await checkbox.check();
    await visibleControl(checkbox, label);
  }
  await button('Apply', dialog).click();
  await visibleControl(button('Apply and remove data', dialog), 'Shared exclusions confirmation');
  await button('Keep index', dialog).click();
  await button('Cancel', dialog).click();
  assert.equal(await page.evaluate(() => localStorage.getItem('tapp-document-cache')), null);
  console.log('PASS', engine, 'Document cache choices and cancellation');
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

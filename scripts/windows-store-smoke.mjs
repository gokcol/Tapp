// Native WebView2 checks on the disposable GitHub Windows runner only.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdir, writeFile, readFile } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
assert.equal(process.platform, 'win32');
assert.equal(process.env.GITHUB_ACTIONS, 'true');
const [modulePath, activation, output] = process.argv.slice(2);
const { chromium } = await import(pathToFileURL(resolve(modulePath)).href);
await mkdir(output, { recursive: true });
const fixture = join(process.env.RUNNER_TEMP, 'Tapp Find sample files');
await mkdir(fixture, { recursive: true });
// These files also appear in the public Store screenshots. Use real, searchable
// samples so a content scan sees the same documents as a filename search.
function samplePdf(line) {
  assert.match(line, /^[a-zA-Z0-9 .,:-]+$/); // ASCII byte offsets and plain PDF string literals
  const stream = 'BT /F1 12 Tf 48 740 Td (' + line + ') Tj ET\n';
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>',
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    '<< /Length ' + stream.length + ' >>\nstream\n' + stream + 'endstream',
  ];
  let pdf = '%PDF-1.4\n';
  const entries = ['0000000000 65535 f '];
  for (const [i, object] of objects.entries()) {
    entries.push(String(pdf.length).padStart(10, '0') + ' 00000 n ');
    pdf += (i + 1) + ' 0 obj\n' + object + '\nendobj\n';
  }
  return pdf + 'xref\n0 ' + entries.length + '\n' + entries.join('\n') +
    '\ntrailer\n<< /Root 1 0 R /Size ' + entries.length + ' >>\nstartxref\n' + pdf.length + '\n%%EOF\n';
}
const samples = {
  'Project notes.txt': [
    'Design review',
    'Use an amber lantern for the opening scene.',
    'Review the production schedule with the lighting team on Tuesday.',
    'Review stage plan.',
    'Review costume sketches.',
    'Review the sound cues.',
    'Review call sheet.',
    'Review invitations.',
    'Review running order.',
  ].join('\r\n'),
  'Meeting notes.txt': 'Studio meeting\r\nThe production schedule now includes a second rehearsal on Friday.',
  'Araştırma notları.txt': 'Sahne tasarımı için renk örnekleri ve ışık notları.',
  'Annual report.pdf': samplePdf('Annual report: A shorter production schedule kept the studio within budget.'),
  'Travel itinerary.pdf': samplePdf('Travel itinerary: The crew arrives in Madrid on Monday. See the production schedule.'),
  'Budget.csv': 'Item,Notes,Cost\r\nStudio rental,Confirmed in the production schedule,2400\r\nLighting,Extra rehearsal,450',
};
for (const [name, data] of Object.entries(samples)) await writeFile(join(fixture, name), data);
const delay = ms => new Promise(r => setTimeout(r, ms));
let browser, pid, page;
try {
  const launched = await promisify(execFile)('powershell.exe', ['-NoProfile', '-File', resolve('scripts/activate-store-app.ps1'), '-ApplicationId', activation]);
  pid = Number(launched.stdout.trim());
  assert.ok(Number.isInteger(pid) && pid > 0);
  for (let i = 0; i < 100; i++) {
    try { browser = await chromium.connectOverCDP('http://127.0.0.1:9222'); break; }
    catch { await delay(500); }
  }
  assert.ok(browser, 'Packaged app must start WebView2');
  for (let i = 0; i < 100; i++) {
    page = browser.contexts().flatMap(c => c.pages()).find(p => /tauri\.localhost|tauri:/.test(p.url()));
    if (page) break;
    await delay(500);
  }
  assert.ok(page, 'Native Tauri application page');
  await page.waitForLoadState('domcontentloaded');
  assert.ok(await page.evaluate(() => Boolean(window.__TAURI_INTERNALS__)), 'Native IPC');
  await page.evaluate(root => localStorage.setItem('myfind-saved', JSON.stringify([{name:'Sample project', roots:[root], rules:[{field:'kind',op:'equals',value:'file'}]}])), fixture);
  await page.reload();
  await page.setViewportSize({width:960, height:640});
  assert.ok(await page.locator('.workspace-bar').evaluate(el => el.scrollWidth <= el.clientWidth));
  // The disposable MSIX is sideloaded. Check that it stays on the Store
  // channel and explains why no live Store lookup is possible.
  const helpMenu = page.getByRole('button', {name:'Help and app information', exact:true});
  const chooseInfo = async (item, title = item) => {
    await helpMenu.click();
    await page.getByRole('menuitem', {name:item, exact:true}).click();
    const view = page.getByRole('dialog', {name:title, exact:true});
    await view.waitFor();
    return view;
  };
  const {version} = JSON.parse(await readFile('package.json', 'utf8'));
  const about = await chooseInfo('About Tapp Find');
  await about.filter({hasText:'Rate on Microsoft Store'}).waitFor();
  assert.ok((await about.innerText()).includes(version));
  assert.doesNotMatch(await about.innerText(), /GitHub/i);
  await about.getByRole('button', {name:/^What’s New/}).click();
  const notes = page.getByRole('dialog', {name:'What’s New', exact:true});
  await notes.filter({hasText:version}).waitFor();
  assert.equal(await page.locator('dialog[open]').count(), 1);
  await page.keyboard.press('Escape');
  await notes.waitFor({state:'hidden'});
  const updates = await chooseInfo('Check for Updates…', 'Updates');
  await updates.filter({hasText:'sideloaded Windows package'}).waitFor();
  assert.match(await updates.innerText(), /Microsoft Store/);
  assert.doesNotMatch(await updates.innerText(), /GitHub|up to date/i);
  const automatic = updates.getByRole('checkbox', {name:'Automatically check for updates', exact:true});
  assert.equal(await automatic.isChecked(), false);
  await updates.getByText('Close', {exact:true}).click();
  await updates.waitFor({state:'hidden'});
  const query = page.getByRole('textbox', {name:'Search query', exact:true});
  const results = page.getByRole('group', {name:'Search results', exact:true});
  const report = results.getByRole('button', {name:/Annual report\.pdf/});
  const status = page.getByRole('status');
  assert.equal(await page.locator('#sidebar').count(), 0);
  await page.getByRole('button', {name:'Saved searches', exact:true}).click();
  await page.getByRole('button', {name:'Sample project', exact:true}).click();
  await page.locator('.scope').click();
  await page.getByRole('menuitem', {name:'Add another folder…'}).waitFor();
  await page.keyboard.press('Escape');
  await page.getByRole('menu', {name:'Search location'}).waitFor({state:'hidden'});
  assert.equal(await query.inputValue(), '');
  await page.setViewportSize({width:1366, height:768});
  await page.getByRole('combobox', {name:'Search mode'}).selectOption('thorough');
  await page.getByRole('button', {name:'Search', exact:true}).click();
  await status.filter({hasText:'Finished · 6 matches'}).waitFor();
  await page.locator('.brand-name').filter({hasText:'Tapp Find'}).waitFor();
  await page.getByText('File & Content Search', {exact:true}).waitFor();
  await results.getByText('Araştırma notları.txt', {exact:true}).waitFor();
  await report.click();
  await page.getByRole('button', {name:'Favorite folder', exact:true}).click();
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('myfind-favorites'))), [fixture]);
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('myfind-recent'))), [fixture]);
  await page.getByRole('textbox', {name:'Filter results', exact:true}).fill('Annual');
  assert.equal(await page.locator('.row').count(), 1);
  await page.getByRole('textbox', {name:'Filter results', exact:true}).fill('');
  await page.getByRole('button', {name:'Compact rows', exact:true}).click();
  assert.equal(await page.locator('.row').first().evaluate(el => el.getBoundingClientRect().height), 38);
  await page.getByRole('button', {name:'Compact rows', exact:true}).click();
  await page.evaluate(async path => window.__TAURI_INTERNALS__.invoke('open_item', {path}), fixture);
  await report.click();
  await page.screenshot({path:join(output, '01-file-search.png')});
  await report.click({button:'right'});
  const actions = page.getByRole('menu', {name:'File actions'});
  await actions.waitFor();
  await page.screenshot({path:join(output, '03-file-actions.png')});
  await page.keyboard.press('Escape');
  await actions.waitFor({state:'detached'});
  // Clear the saved manual rule so this search tests the query on its own.
  await page.getByRole('button', {name:'Clear all', exact:true}).click();
  await query.fill('PDF files');
  await query.press('Enter');
  await status.filter({hasText:'Finished · 2 matches'}).waitFor();
  const rules = page.getByRole('button', {name:'Rules (1)', exact:true});
  if (await rules.getAttribute('aria-expanded') === 'false') await rules.click();
  const rule = page.getByRole('group', {name:'Rule 1', exact:true});
  assert.equal(await rule.getByLabel('Attribute').inputValue(), 'extension');
  assert.equal(await rule.getByLabel('Operator').inputValue(), 'equals');
  assert.equal(await rule.getByLabel('Value').inputValue(), 'pdf');
  await page.screenshot({path:join(output, '02-search-rules.png')});
  const csv = join(fixture, 'results.csv');
  await page.evaluate(async ({csv,fixture}) => {
    await window.__TAURI_INTERNALS__.invoke('export_csv', {path:csv, rows:[{name:'=test.txt',path:fixture,size:1,modified:0,created:null,accessed:null,extension:'txt',kind:'file'}]});
  }, {csv,fixture});
  assert.match(await readFile(csv,'utf8'), /"'=test.txt"/);
  // Verify the packaged process can complete an indexed query (index coverage is environment-dependent).
  await page.getByRole('combobox', {name:'Search mode'}).selectOption('fast');
  await page.getByRole('button', {name:'Search', exact:true}).click();
  await status.filter({hasText:'Finished'}).filter({hasText:'Indexed coverage only'}).waitFor({timeout:45000});
  const indexStatus = await status.innerText();
  // Hosted runners may have no indexed folders. Either indexed hits or a
  // clean, bounded return with the explicit coverage warning are acceptable.
  assert.match(indexStatus, /Finished .*Indexed coverage only/);
  assert.doesNotMatch(indexStatus, /powershell|cmd\.exe/i);

  // Keep the existing search checks and Store screenshots in the default layout.
  const settings = page.getByRole('button', {name:'Appearance settings', exact:true});
  const appearance = page.getByRole('dialog', {name:'Appearance', exact:true});
  const appearanceButton = name => appearance.getByRole('button', {name, exact:true});
  const selectedPreset = name => appearance.getByRole('button', {name, exact:true, pressed:true}).waitFor();
  async function openAppearance() {
    await settings.click();
    await appearance.waitFor();
  }
  async function closeAppearance(action, toolbar, density) {
    if (action === 'Escape') await page.keyboard.press('Escape');
    else await appearanceButton(action).click();
    await appearance.waitFor({state:'hidden'});
    await page.locator(`html[data-toolbar="${toolbar}"][data-density="${density}"]`).waitFor({state:'attached'});
  }
  await openAppearance();
  const sidebar = appearance.getByRole('checkbox', {name:'Show folder sidebar'});
  await sidebar.check();
  await page.locator('#sidebar').waitFor();
  await appearanceButton('Minimal').click();
  await selectedPreset('Minimal');
  await closeAppearance('Apply', 'icons', 'compact');
  // Each dismissal must discard the preview and preserve the last applied preset.
  for (const action of ['Close', 'Escape', 'Cancel', 'Apply']) {
    await openAppearance();
    await selectedPreset('Minimal');
    await appearanceButton('Restore defaults').click();
    await selectedPreset('Classic');
    if (action === 'Apply') await closeAppearance(action, 'labels', 'comfortable');
    else await closeAppearance(action, 'icons', 'compact');
  }

  assert.equal(await page.locator('#sidebar').count(), 0);
  const phrase = 'amber lantern';
  await page.getByRole('button', {name:'Clear all', exact:true}).click();
  await page.getByRole('combobox', {name:'Search scope', exact:true}).selectOption('content');
  const indexSettings = page.getByRole('button', { name: 'Index and OCR settings' });
  await indexSettings.click();
  const indexToggle = page.getByRole('checkbox', { name: 'Local index' });
  assert.equal(await indexToggle.isChecked(), false);
  assert.equal(await page.getByRole('radio', { name:'Disabled', exact:true }).isChecked(), true);
  await page.getByRole('radio', { name:'Selected folders', exact:true }).check();
  await page.getByRole('button', { name:'Use current folders', exact:true }).click();
  await page.getByRole('button', { name:'Remove cached folder ' + fixture, exact:true }).waitFor();
  await page.getByRole('combobox', {name:'Search as you type'}).selectOption('400');
  await page.getByRole('dialog').getByRole('button', { name:'Apply', exact:true }).click();
  await page.waitForFunction(async root => {
    const s = await window.__TAURI_INTERNALS__.invoke('index_status');
    return s.ready.includes(root) && s.documents > 0 && !s.running;
  }, fixture);
  // Verify each preview independently. A prior successful preview must
  // never satisfy the next assertion while the debounce timer is pending.
  for (const term of [phrase, 'opening scene', phrase]) {
    await query.fill(term);
    await status.filter({hasText:/Preview · 1 match\b/}).waitFor();
    await page.locator('.inline-preview mark').filter({hasText:term}).waitFor();
  }
  assert.equal(await page.getByRole('combobox', {name:'Search mode'}).inputValue(), 'hybrid');
  await query.press('Enter');
  await status.filter({hasText:/Finished · 1 match\b/}).waitFor();
  const note = results.locator('.row').filter({hasText:'Project notes.txt'});
  const highlight = note.locator('.inline-preview mark');
  await highlight.waitFor();
  assert.equal(await highlight.textContent(), phrase);
  await note.click();
  const matches = page.getByRole('tabpanel', {name:'Matches', exact:true});
  await matches.waitFor();
  assert.equal(await matches.locator('.preview-location').textContent(), 'Line 2');
  assert.equal(await matches.locator('.match-excerpt mark').textContent(), phrase);
  assert.match(await matches.locator('.match-excerpt').textContent(), /for the opening scene/);
  await query.fill('production schedule');
  await query.press('Enter');
  await status.filter({hasText:/Finished · 5 matches/}).waitFor();
  await note.click();
  await matches.locator('.match-excerpt mark').filter({hasText:'production schedule'}).waitFor();
  await page.screenshot({path:join(output, '04-content-search.png'), animations:'disabled'});
  await query.fill('opening scene');
  await query.press('Enter');
  await status.filter({hasText:/Finished · 1 match.*[1-9]\d* reused/}).waitFor();
  assert.equal(await highlight.textContent(), 'opening scene');
  await page.getByRole('combobox', {name:'Search mode'}).selectOption('local');
  await query.press('Enter');
  await status.filter({hasText:/Finished · 1 match.*Local snapshot only/}).waitFor();
  assert.equal(await highlight.textContent(), 'opening scene');
  await page.getByRole('button', {name:'Search within results',exact:true}).click();
  await page.getByLabel('Refinement scope').selectOption('expression');
  await page.getByLabel('Refinement query').fill('amber NEAR/1 lantern AND NOT draft');
  await page.getByRole('button', {name:'Search results',exact:true}).click();
  await page.getByRole('button', {name:'Back to results'}).waitFor();
  await page.locator('.inline-preview mark').filter({hasText:/^amber$/i}).waitFor();
  await page.getByRole('button', {name:'Back to results'}).click();
  assert.equal(await highlight.textContent(), 'opening scene');
  await page.getByRole('combobox', {name:'Search scope',exact:true}).selectOption('expression');
  await query.fill('Review');
  await query.press('Enter');
  await note.locator('.inline-preview mark').filter({hasText:/^review$/i}).waitFor();
  await note.click();
  // The row streams only one excerpt. The selected document fetches its
  // first five matches on demand, with the next page starting at match six.
  await matches.getByRole('button', {name:'Match 5, Line 6', exact:true}).waitFor();
  await matches.getByRole('button', {name:'Next page of matches'}).click();
  await matches.locator('.preview-location').filter({hasText:/Line 7/}).waitFor();
  await matches.getByRole('button', {name:'Previous page of matches'}).click();
  await matches.locator('.preview-location').filter({hasText:/^Line 1$/}).waitFor();
  await page.getByRole('combobox', {name:'Search scope',exact:true}).selectOption('smart');
  await query.fill('Documents about amber lantern');
  await query.press('Enter');
  await status.filter({hasText:/Finished · .*Local snapshot only/}).waitFor();
  await note.locator('.inline-preview mark').filter({hasText:/^amber lantern$/i}).waitFor();
  await note.click();
  await page.getByRole('button',{name:'Find related documents',exact:true}).click();
  await page.getByRole('button',{name:'Back to results'}).click();
  assert.equal(await highlight.textContent(),phrase);
  await page.getByRole('button', {name:'Explore files',exact:true}).click();
  const explore = page.locator('dialog.explore');
  await explore.getByRole('button', {name:'Summarize'}).click();
  await explore.locator('.quote').filter({hasText:'amber lantern'}).first().waitFor();
  await explore.getByRole('button', {name:'Ask',exact:true}).click();
  await explore.getByLabel('Your question').fill('What is used for the opening scene?');
  await explore.getByRole('button', {name:'Ask question'}).click();
  await explore.locator('.quote').filter({hasText:'amber lantern'}).locator('.citation').filter({hasText:'Line 2'}).waitFor();
  await page.screenshot({path:join(output, '05-explore-ask.png'), animations:'disabled'});
  await explore.getByRole('button', {name:'Close',exact:true}).click();
  await indexSettings.click();
  await page.getByRole('button', {name: 'Clear entire index'}).click();
  await page.getByRole('button', {name: 'Confirm deletion for all folders'}).click();
  await page.getByText('Index cleared for all folders.', {exact:true}).waitFor();
  await writeFile(join(output, 'native-smoke.json'), JSON.stringify({packagedActivation:true,storeUpdateRouting:true,metadataSearch:true,naturalLanguageRules:true,unicodeFileNames:true,csvFormulaEscaping:true,favorites:true,recentFolders:true,resultFilter:true,compactRows:true,openFolder:true,indexStatus,workspaceAndSidebar:true,appearanceRoundTrip:true,contentSearch:true,highlightedExcerpt:true,localIndexReuseAndClear:true,livePreview:true,localSnapshot:true,withinResults:true,expression:true,matchPaging:true,smartTopics:true,relatedDocuments:true,citedAnswers:true},null,2));
} catch (error) {
  if (page) {
    await page.screenshot({path:join(output, 'failure.png')}).catch(()=>{});
    await writeFile(join(output, 'failure.txt'), await page.locator('body').innerText()).catch(()=>{});
  }
  throw error;
} finally {
  await browser?.close().catch(()=>{});
  if(pid) await promisify(execFile)('taskkill',['/PID',String(pid),'/T','/F']).catch(()=>{});
}

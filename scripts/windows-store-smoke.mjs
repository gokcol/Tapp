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
for (const name of ['Project notes.txt', 'Meeting notes.txt', 'Araştırma notları.txt', 'Annual report.pdf', 'Travel itinerary.pdf', 'Budget.csv']) {
  await writeFile(join(fixture, name), 'Synthetic metadata-search fixture.\n');
}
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
  await page.setViewportSize({width:1366, height:768});
  await page.getByRole('button', {name:'Sample project', exact:true}).click();
  await page.getByRole('combobox', {name:'Search mode'}).selectOption('thorough');
  await page.getByRole('button', {name:'Search', exact:true}).click();
  await page.getByRole('status').filter({hasText:'Finished · 6 matches'}).waitFor();
  await page.locator('.brand-name').filter({hasText:'Tapp Find'}).waitFor();
  await page.getByText('File & Content Search', {exact:true}).waitFor();
  await page.getByRole('button', {name:/Annual report.pdf/}).click();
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
  await page.getByRole('button', {name:/Annual report.pdf/}).click();
  await page.screenshot({path:join(output, '01-file-search.png')});
  await page.locator('.row').first().click({button:'right'});
  await page.getByRole('dialog', {name:'File actions'}).waitFor();
  await page.screenshot({path:join(output, '03-file-actions.png')});
  await page.keyboard.press('Escape');
  assert.equal(await page.getByRole('dialog', {name:'File actions'}).count(), 0);
  await page.getByPlaceholder('PDF files modified last month, or a filename').fill('PDF files');
  await page.getByRole('button', {name:'Interpret', exact:true}).click();
  await page.getByRole('button', {name:'Search', exact:true}).click();
  await page.getByRole('status').filter({hasText:'Finished · 2 matches'}).waitFor();
  await page.screenshot({path:join(output, '02-search-rules.png')});
  const csv = join(fixture, 'results.csv');
  await page.evaluate(async ({csv,fixture}) => {
    await window.__TAURI_INTERNALS__.invoke('export_csv', {path:csv, rows:[{name:'=test.txt',path:fixture,size:1,modified:0,created:null,accessed:null,extension:'txt',kind:'file'}]});
  }, {csv,fixture});
  assert.match(await readFile(csv,'utf8'), /"'=test.txt"/);
  // Verify the packaged process can complete an indexed query (index coverage is environment-dependent).
  await page.getByRole('combobox', {name:'Search mode'}).selectOption('fast');
  await page.getByRole('button', {name:'Search', exact:true}).click();
  await page.getByRole('status').filter({hasText:'Finished'}).waitFor({timeout:45000});
  const indexStatus = await page.getByRole('status').innerText();
  await writeFile(join(output, 'native-smoke.json'), JSON.stringify({packagedActivation:true,metadataSearch:true,naturalLanguageRules:true,unicodeFileNames:true,csvFormulaEscaping:true,favorites:true,recentFolders:true,resultFilter:true,compactRows:true,openFolder:true,indexStatus},null,2));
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

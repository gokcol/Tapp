// Run each revision in a fresh process with the same Node version and dependencies.
//   mkdir -p artifacts/ui-baseline
//   git archive <revision> src | tar -xf - -C artifacts/ui-baseline
//   node --expose-gc scripts/benchmark-results.mjs artifacts/ui-baseline
//   node --expose-gc scripts/benchmark-results.mjs
// Optional arguments: project root, target milliseconds per batch, total rows.
// This measures production React and jsdom, excluding native IPC, disk I/O and paint.
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { monitorEventLoopDelay } from 'node:perf_hooks';
import { setTimeout as delay } from 'node:timers/promises';
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';
import { loadComponents } from '../tests/helpers/load-components.mjs';

const [project = '.', interval = '8', total = '50000'] = process.argv.slice(2);
const batchMs = Number(interval), count = Number(total), batchSize = 100;
assert.ok(Number.isFinite(batchMs) && batchMs >= 0, 'Batch interval must be nonnegative');
assert.ok(count >= 1000 && count <= 50000 && count % batchSize === 0, 'Use 1,000–50,000 rows in multiples of 100');

// Reproducible mixed names, repeated across directories to exercise path tie breaks.
// Replay the real serialized multi-hit rows from benchmark_preview_payload.
// Keep the source bytes outside the measured heap. Parse each batch as it arrives.
const replay = process.env.TAPP_BENCH_REPLAY;
const lines = replay && readFileSync(resolve(replay, 'preview.ndjson'), 'utf8').trimEnd().split('\n');
if (lines) assert.equal(lines.length, count);
const rows = lines ? lines.map((line, index) => {
  const { name, path, match_count, previews } = JSON.parse(line);
  assert.equal(match_count, 5);
  assert.equal(previews[0].hit, 'annual budget');
  return { name, path, index };
}) : Array.from({ length: count }, (_, i) => {
  const extension = ['txt', 'pdf', 'png', 'xlsx'][i % 4];
  const name = ['Report', 'Scan', 'Photo', 'Notes', 'Plan'][i % 5] + '-' + (i % 10000) + '.' + extension;
  const path = '/sample/Projects/Folder-' + Math.floor(i / 100) + '/' + name;
  const modified = 1700000000000 + i * 60000;
  return { name, path, extension, kind: 'file', size: 12345 + i, modified, created: modified, accessed: modified };
});
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
const expected = [...rows].sort((a, b) => names.compare(a.name, b.name) || names.compare(a.path, b.path));
let seed = 12345;
for (let i = rows.length - 1; i > 0; i--) {
  seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
  const j = Math.floor((seed / 2 ** 32) * (i + 1));
  [rows[i], rows[j]] = [rows[j], rows[i]];
}

process.env.NODE_ENV = 'production';
const dom = new JSDOM('<!doctype html><div id="root"></div>', { url: 'http://localhost', pretendToBeVisual: true });
for (const key of ['window', 'document', 'navigator', 'HTMLElement', 'HTMLInputElement', 'localStorage',
  'requestAnimationFrame', 'cancelAnimationFrame']) {
  Object.defineProperty(globalThis, key, { configurable: true, value: dom.window[key] });
}
const { createElement } = await import('react');
const { createRoot } = await import('react-dom/client');
let listener, id, exported;
const { AppLayout } = loadComponents(resolve(project, 'src/components/AppLayout.tsx'), {
  '@tauri-apps/api/core': { Channel: class { constructor(handler) { this.onmessage = handler; } }, invoke: async (command, args) => {
    if (command === 'home') return '/sample';
    if (command === 'search') {
      id = args.id;
      if (args.results) listener = ({ payload }) => args.results.onmessage(payload.event);
    }
    if (command === 'export_csv') exported = args.rows;
  } },
  '@tauri-apps/api/event': { listen: async (_, receive) => { listener = receive; return () => {}; } },
  '@tauri-apps/plugin-dialog': { save: async () => '/sample/mock.csv' },
  '@tauri-apps/plugin-opener': {},
});
const find = selector => document.querySelector(selector);
async function waitFor(condition, description) {
  const deadline = performance.now() + 10000;
  while (!condition()) {
    assert.ok(performance.now() < deadline, 'Timed out waiting for ' + description);
    await delay(2);
  }
}
const root = createRoot(find('#root'));
root.render(createElement(AppLayout));
await waitFor(() => find('.searchbox .primary:enabled'), 'search readiness');
find('.searchbox .primary').click();
await waitFor(() => id && listener && find('.searchbox .stop'), 'search start');
const emit = event => listener({ payload: { id, event } });

// Count only sorts on file rows. Merge work and React reconciliation are
// included in total CPU time, regardless of the sorting strategy.
let sorts = 0, sortedRows = 0, sortMs = 0;
const nativeSort = Array.prototype.sort;
Array.prototype.sort = function (compare) {
  if (!this[0]?.path || !this[0]?.name) return nativeSort.call(this, compare);
  sorts++;
  sortedRows += this.length;
  const t = performance.now();
  const result = nativeSort.call(this, compare);
  sortMs += performance.now() - t;
  return result;
};

let firstRowsMs, visibleUpdates = 0, lastCount;
const observer = new window.MutationObserver(() => {
  const current = find('.resultsbar strong')?.textContent;
  if (current && current !== lastCount && find('.row')) {
    lastCount = current;
    firstRowsMs ??= performance.now() - start;
    visibleUpdates++;
  }
});
observer.observe(find('.results').parentElement, { childList: true, subtree: true, characterData: true });
const lag = monitorEventLoopDelay({ resolution: 10 });
global.gc?.();
const initialHeap = process.memoryUsage().heapUsed;
let peakHeap = initialHeap;
lag.enable();
const initialCpu = process.cpuUsage();
const start = performance.now();
// Absolute deadlines avoid adding the duration of a render to every interval.
// Even when behind, each native event gets its own task in the event loop.
for (let offset = 0; offset < count; offset += batchSize) {
  await delay(Math.max(0, start + offset / batchSize * batchMs - performance.now()));
  const group = rows.slice(offset, offset + batchSize);
  emit({ type: 'batch', rows: lines ? group.map(r => JSON.parse(lines[r.index])) : group, scanned: offset + batchSize, source: 'filesystem' });
  peakHeap = Math.max(peakHeap, process.memoryUsage().heapUsed);
}
await delay(0);
emit({ type: 'done', count, seconds: (performance.now() - start) / 1000, skipped: 0, cancelled: false, limited: false, warnings: [] });
await waitFor(() => find('footer').textContent.includes('Finished') &&
  find('.resultsbar strong')?.textContent === count.toLocaleString() + ' results', 'final count');
const elapsed = performance.now() - start;
const cpu = process.cpuUsage(initialCpu);
lag.disable();
observer.disconnect();
Array.prototype.sort = nativeSort;
peakHeap = Math.max(peakHeap, process.memoryUsage().heapUsed);
global.gc?.();
const retained = process.memoryUsage().heapUsed - initialHeap;
assert.ok(visibleUpdates > 1, 'Expected progressive results before completion');

// Outside the timed region, verify the virtual list at three positions and
// the full, duplicate-free path set sent to the mocked CSV export.
const viewport = find('.scroll');
const height = parseFloat(find('.row').style.height);
for (const index of [0, count / 2, count - 1]) {
  viewport.scrollTop = index * height;
  viewport.dispatchEvent(new window.Event('scroll'));
  await waitFor(() => [...document.querySelectorAll('.row')].some(row => row.title === expected[index].path), 'sorted row ' + index);
  for (const row of document.querySelectorAll('.row')) {
    const rank = parseFloat(row.parentElement.style.top) / height;
    assert.equal(row.title, expected[rank].path);
  }
}
find('.resultsbar button[title*="CSV"]').click();
await waitFor(() => exported, 'export');
assert.equal(exported.length, count);
assert.deepEqual(new Set(exported.map(row => row.path)), new Set(rows.map(row => row.path)));
root.unmount();
dom.window.close();
console.log(JSON.stringify({
  project, node: process.version, rows: count, batchSize, batchMs, gcBeforeRun: !!global.gc,
  firstRowsMs: Math.round(firstRowsMs), elapsedMs: Math.round(elapsed), cpuMs: Math.round((cpu.user + cpu.system) / 1000),
  visibleUpdates, sorts, sortedRows, sortMs: Math.round(sortMs),
  retainedMiB: global.gc ? Math.round(retained / 10485.76) / 100 : null,
  peakHeapGrowthMiB: Math.round((peakHeap - initialHeap) / 1048576),
  eventLoopP95Ms: Math.round(lag.percentile(95) / 1e6), eventLoopMaxMs: Math.round(lag.max / 1e6),
  verified: true,
}, null, 2));

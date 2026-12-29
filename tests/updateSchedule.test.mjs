import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { loadComponents } from './helpers/load-components.mjs';

const {
  readUpdates, nextCheckDelay, checkSucceeded, checkFailed, dismissUpdate, hasUpdateNotice,
} = loadComponents(fileURLToPath(new URL('../src/updateSchedule.ts', import.meta.url)), {});
const github = { channel: 'github', installed: '2.2.1' };
const store = { ...github, channel: 'store' };
const available = { ...github, available: true, version: '2.2.2' };
const now = Date.UTC(2026, 11, 1);
const hour = 3_600_000;
const fresh = readUpdates(null, github);
const enabled = { ...fresh, automatic: true };
const restart = (prefs, info = github) => readUpdates(JSON.stringify(prefs), info);

test('automatic checks are opt-in, including after malformed preferences or a manual check', () => {
  for (const raw of [null, 'null', '{', '{}', '{"automatic":"true"}', '{"automatic":1}']) {
    assert.deepEqual(readUpdates(raw, github), fresh);
  }
  const manual = restart(checkSucceeded(fresh, available, now));
  assert.equal(nextCheckDelay(manual, now + 48 * hour), null);
  assert.equal(hasUpdateNotice(manual), false);
  assert.equal(manual.lastCheck, now);
  assert.equal(nextCheckDelay(enabled, now), 0);
});

test('the 24-hour interval survives restarts, sleep and system clock changes', () => {
  const checked = restart(checkSucceeded(enabled, { ...github, available: false, version: null }, now));
  assert.equal(nextCheckDelay(checked, now), 24 * hour);
  assert.equal(nextCheckDelay(checked, now + 24 * hour - 1), 1);
  assert.equal(nextCheckDelay(checked, now + 24 * hour), 0);
  assert.equal(nextCheckDelay(checked, now + 48 * hour), 0);
  assert.equal(nextCheckDelay(checked, now - 1), 24 * hour);
  assert.equal(hasUpdateNotice(checked), false);
});

test('all attempts including failures use a full day without losing a previous result', () => {
  const offline = restart(checkFailed(enabled, now));
  assert.equal(offline.lastCheck, 0);
  assert.equal(nextCheckDelay(offline, now), 24 * hour);
  assert.equal(nextCheckDelay(offline, now + 24 * hour - 1), 1);
  const retry = restart(checkFailed(offline, now + hour / 2));
  assert.equal(nextCheckDelay(retry, now + hour / 2), 24 * hour);
  assert.equal(nextCheckDelay(retry, now - 24 * hour), 24 * hour);
  const success = checkSucceeded(retry, available, now + 5 * hour);
  assert.equal(success.failed, false);
  const failed = restart(checkFailed(success, now + 30 * hour));
  assert.equal(failed.lastCheck, success.lastCheck);
  assert.deepEqual(failed.report, available);
  assert.equal(nextCheckDelay(failed, now + 30 * hour), 24 * hour);
  assert.equal(nextCheckDelay({ ...failed, automatic: false }, now), null);
});

test('GitHub dismissals follow the available version across successful checks and restarts', () => {
  const checked = restart(checkSucceeded(enabled, available, now));
  assert.equal(hasUpdateNotice(checked), true);
  const dismissed = restart(dismissUpdate(checked));
  assert.equal(hasUpdateNotice(dismissed), false);
  assert.equal(hasUpdateNotice(checkSucceeded(dismissed, available, now)), false);
  assert.equal(hasUpdateNotice(checkSucceeded(dismissed, { ...available, version: '2.3.0' }, now)), true);
});

test('a Store notice is dismissed until a fresh positive result arrives', () => {
  const positive = { ...store, available: true, version: null };
  const checked = checkSucceeded({ ...readUpdates(null, store), automatic: true }, positive, now);
  assert.equal(hasUpdateNotice(checked), true);
  const dismissed = restart(dismissUpdate(checked), store);
  assert.equal(hasUpdateNotice(checkFailed(dismissed, now)), false);
  assert.equal(hasUpdateNotice(checkSucceeded(dismissed, positive, now + 24 * hour)), true);
});

test('upgrades preserve daily throttling, changed channels clear opt-in and Apple never checks', () => {
  const prefs = { ...enabled, seenNotes: github.installed };
  const cached = checkFailed(dismissUpdate(checkSucceeded(prefs, available, now)), now + hour);
  const restored = restart(cached, { ...github, installed: '2.2.2' });
  assert.equal(nextCheckDelay(restored, now + hour), 24 * hour);
  assert.equal(restored.report, null);
  assert.equal(hasUpdateNotice(restored), false);
  for (const channel of ['store', 'apple']) {
    const other = restart(cached, { ...github, channel });
    assert.equal(other.automatic, false);
    assert.equal(nextCheckDelay(other, now), null);
  }
  assert.equal(nextCheckDelay({ ...enabled, channel:'apple' }, now), null);
  const legacy = restart({ ...enabled, retryAt:now + hour / 2 });
  assert.equal(nextCheckDelay(legacy, now), 24 * hour);
  const upgraded = restart({ ...enabled, retryAt:now + hour / 2 }, { ...github, installed: '2.2.2' });
  assert.equal(nextCheckDelay(upgraded, now), 24 * hour);
});

test('only valid release metadata is cached and unchecked strings are discarded', () => {
  const result = { ...available, url: 'https://example.org', notes: 'Notes' };
  const prefs = checkSucceeded(enabled, result, now);
  assert.deepEqual(prefs.report, available);
  assert.deepEqual(restart({ ...prefs, report: result, seenNotes: result.url }), prefs);
  for (const report of [null, { ...available, channel: 'store' }, { ...available, installed: '2.1.0' },
    { ...available, version: null }, { ...available, version: result.url }, { ...available, available: 'yes' }]) {
    assert.deepEqual(restart({ ...prefs, report }), { ...enabled, lastAttempt:now });
  }
  assert.deepEqual(restart({ ...prefs, lastCheck: -1, lastAttempt: -1, retryAt: '1' }), enabled);
});

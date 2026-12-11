import { test } from 'node:test';
import assert from 'node:assert/strict';
import { containingFolder, uniqueFolders, folderName } from '../src/locations.mjs';

test('containing folders preserve Unix and Windows volume roots and UNC shares', () => {
  assert.equal(containingFolder('/report.txt'), '/');
  assert.equal(containingFolder('C:\\report.txt'), 'C:\\');
  assert.equal(containingFolder('C:/report.txt'), 'C:/');
  assert.equal(containingFolder('\\\\server\\share\\report.txt'), '\\\\server\\share');
  assert.equal(containingFolder('/projects/report.txt'), '/projects');
  assert.equal(folderName('/'), '/');
});

test('folder identity deduplicates Windows spelling without merging case-sensitive Unix paths', () => {
  assert.deepEqual(uniqueFolders(['C:\\Work', 'c:/work/', '/Work', '/work', '/work/', '/', '///']), ['C:\\Work', '/Work', '/work', '/']);
});

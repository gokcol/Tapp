import{test}from'node:test';import assert from'node:assert/strict';import{parse}from'../src/parser.mjs';
const now=new Date(2026,10,15);for(const[lang,text]of Object.entries({en:'PDF files modified last month',de:'PDF-Dateien letzten Monat geändert',fr:'Fichiers PDF modifiés le mois dernier',es:'Archivos PDF modificados el mes pasado',tr:'Geçen ay değiştirilen PDF dosyaları'})){test(lang+' produces identical criteria',()=>{const r=parse(text,lang,now).rules;assert.equal(r[0].value,'pdf');assert.equal(r.length,3);assert.equal(Number(r[1].value),new Date(2026,9,1).getTime()-1);});}test('literal filenames preserved',()=>assert.deepEqual(parse('annual report').rules,[{field:'name',op:'contains',value:'annual report'}]));test('localized decimal units',()=>assert.equal(parse('PDF plus de 1,5 Mo','fr').rules[1].value,'1500000'));

// Imported pack patterns must fail validation before they reach parse().
import {validatePattern, packs} from '../src/parser.mjs';

test('filenames and word fragments do not accidentally become metadata filters', () => {
  for (const name of ['annual report.pdf', 'images.jpg', 'pdfviewer', 'photos_last_week', 'last month.csv', 'backup100MB', 'PDF-viewer']) {
    assert.deepEqual(parse(name).rules, [{ field: 'name', op: 'contains', value: name }], name);
  }
  for (const [language, name] of [['tr', 'resimlerim'], ['fr', 'éphotos'], ['es', 'imágenes.jpg']]) {
    assert.deepEqual(parse(name, language).rules, [{ field: 'name', op: 'contains', value: name }]);
  }
});

test('quoted filename fragments remain literal while unquoted filters still apply', () => {
  assert.deepEqual(parse('"images last month 1 GB.pdf"').rules, [
    { field: 'name', op: 'contains', value: 'images last month 1 GB.pdf' },
  ]);
  assert.deepEqual(parse('"PDF" images over 1.5MB "Final"').rules, [
    { field: 'extension', op: 'regex', value: '^(jpg|jpeg|png|gif|webp|heic|tiff|svg)$' },
    { field: 'size', op: 'greater', value: '1500000' },
    { field: 'name', op: 'contains', value: 'PDF' },
    { field: 'name', op: 'contains', value: 'Final' },
  ]);
});

test('standalone extension and plural PDF requests retain their filters', () => {
  for (const query of ['pdf', '.PDF', '*.pdf', 'PDFs over 20 MB']) {
    assert.deepEqual(parse(query).rules[0], { field: 'extension', op: 'equals', value: 'pdf' });
  }
});
test('language patterns reject malformed Unicode regex syntax', () => {
  for (const pattern of ['[', '(', '\\q']) assert.throws(() => validatePattern(pattern, 'pdf'), SyntaxError);
  assert.throws(() => validatePattern(null, 'pdf'), /must be a string/);
  assert.throws(() => validatePattern('x'.repeat(201), 'pdf'), /exceeds 200/);
});
test('language pattern validation accepts built-in patterns and rejects unsupported lookarounds', () => {
  for (const pack of Object.values(packs)) {
    for (const key of ['pdf', 'images', 'month', 'week', 'large', 'modified', 'created']) {
      assert.doesNotThrow(() => validatePattern(pack[key], key));
    }
  }
  for (const pattern of ['(?=a)', '(?!a)', '(?<=a)', '(?<!a)']) assert.throws(() => validatePattern(pattern, 'pdf'), /unsupported/);
});

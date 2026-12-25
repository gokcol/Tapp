import test from 'node:test';
import assert from 'node:assert/strict';
import { parseSmart } from '../src/smartQuery.mjs';
import { parse, packs, IMAGE_EXTENSIONS } from '../src/parser.mjs';

const now = new Date(2026, 0, 3, 12);
const topic = value => ({ field: 'content', op: 'smart', value });
const within = (value, field = 'modified') => ({ field, op: 'within', value });
const pdf = { field: 'extension', op: 'equals', value: 'pdf' };
const smart = (text, language = 'en') => parseSmart(text, language, now).rules;

test('Smart keeps geography and the full topic while extracting a rolling date', () => {
  assert.deepEqual(parseSmart('Documents related to information security audits conducted in Germany during the last two years.'), {
    rules: [topic('information security audits conducted in Germany'), within('2 years')], range: undefined,
  });
  assert.deepEqual(smart('Find all PDF files about energy in Türkiye under 2 MB created within the past six months'), [
    topic('energy in Türkiye'), pdf, { field: 'size', op: 'less', value: '2000000' }, within('6 months', 'created'),
  ]);
});

for (const [language, query, subject] of [
  ['en', 'PDFs about insurance in Germany during the last two years', 'insurance in Germany'],
  ['de', 'PDF-Dateien über Versicherungen in Deutschland in den letzten zwei Jahren', 'Versicherungen in Deutschland'],
  ['fr', 'Documents PDF sur les assurances en Allemagne au cours des deux dernières années', 'les assurances en Allemagne'],
  ['es', 'Archivos PDF sobre seguros en Alemania durante los últimos dos años', 'seguros en Alemania'],
  ['tr', 'Son iki yılda Almanya’daki sigortalar hakkındaki PDF dosyalarını göster', 'Almanya’daki sigortalar'],
]) {
  test(language + ' Smart finds the same filters without translating the topic', () => {
    assert.deepEqual(smart(query, language), [topic(subject), pdf, within('2 years')]);
  });
}

test('Smart shares Name calendar month boundaries and keeps their template index for saved filters', () => {
  for (const [language, query] of Object.entries({
    en: 'PDF files modified last month', de: 'PDF-Dateien letzten Monat geändert',
    fr: 'Fichiers PDF modifiés le mois dernier', es: 'Archivos PDF modificados el mes pasado',
    tr: 'Geçen ay değiştirilen PDF dosyaları',
  })) {
    const { rules, range } = parse(query, language, now);
    assert.deepEqual(parseSmart(query, language, now), { rules, range }, language);
  }
  const { rules, range } = parseSmart('PDFs about Helsinki over 4 MB created last month', 'en', now);
  assert.deepEqual(range, { index: 3, period: 'month' });
  assert.deepEqual(rules.slice(range.index), [
    { field: 'created', op: 'after', value: String(new Date(2025, 11, 1).getTime() - 1) },
    { field: 'created', op: 'before', value: String(new Date(2026, 0, 1).getTime()) },
  ]);
});

test('Smart rolling values use the existing rule editor units and field names', () => {
  for (const [language, query, value] of [
    ['en', 'created within the last 24 hours', '24 hours'],
    ['de', 'in den letzten drei Tagen erstellt', '3 days'],
    ['fr', 'créés ces 2 dernières semaines', '2 weeks'],
    ['es', 'creados en los últimos 10 meses', '10 months'],
    ['tr', 'SON İKİ YILDA OLUŞTURULAN', '2 years'],
  ]) {
    assert.deepEqual(smart(query, language), [within(value, 'created')], query);
  }
  assert.deepEqual(smart('fuel costs last week'), [topic('fuel costs'), within('7 days')]);
  assert.deepEqual(smart('frais depuis 14 jours', 'fr'), [topic('frais'), within('14 days')]);
  assert.deepEqual(smart('SON İKİ YILDAKİ ALMANYA İLE İLGİLİ BELGELERİ BUL', 'tr'), [
    topic('ALMANYA'), within('2 years'),
  ]);
});

test('Smart requires explicit size comparisons and accepts decimal and localized units', () => {
  for (const [lang, query] of [
    ['en', 'over 1.5 MB'], ['de', 'größer als 1,5 MB'], ['es', 'más de 1,5 MB'],
    ['fr', 'plus de 1,5 Mo'], ['tr', '1,5 MB’den büyük'],
  ]) assert.deepEqual(smart(query, lang), [{ field: 'size', op: 'greater', value: '1500000' }], query);
  assert.deepEqual(smart('bütçe 300 KB’den küçük', 'tr'), [
    topic('bütçe'), { field: 'size', op: 'less', value: '300000' },
  ]);
  assert.deepEqual(smart('budget <1GB'), [topic('budget'), { field: 'size', op: 'less', value: '1000000000' }]);
});

test('Smart preserves ordinary words, filenames, ambiguous numbers and unsupported time phrases', () => {
  for (const value of [
    'lease for two years', 'forecast over 20 years', 'a 2 GB drive', 'last 0 weeks', 'past 1001 weeks',
    'travel_2024.pdf', 'last month.csv', 'pdfviewer', 'ZIP code', 'word count', 'images.jpg',
    'autumn 2025', 'JSON schema', 'payment in 3 months', 'budget under 999999999999 TB',
  ]) assert.deepEqual(smart(value), [topic(value)], value);
  assert.deepEqual(smart('documents about PDF compression'), [topic('PDF compression')]);
  assert.deepEqual(smart('PDFs about the last month of a financial year'), [topic('the last month of a financial year'), pdf]);
  assert.deepEqual(smart('   '), []);
});

test('Quoted content is protected throughout typing, including escaped quotes and repeated whitespace', () => {
  assert.deepEqual(smart('PDFs about "security  last year" created in the past week'),
    [topic('security  last year'), pdf, within('1 weeks', 'created')]);
  assert.deepEqual(smart('"last two weeks under 1MB PDFs'), [topic('last two weeks under 1MB PDFs')]);
  assert.deepEqual(smart('"read \\"PDFs\\" last month" “over 4 MB”'), [topic('read "PDFs" last month over 4 MB')]);
  assert.deepEqual(smart('„letzten Monat“', 'de'), [topic('letzten Monat')]);
  assert.deepEqual(smart('«mois dernier»', 'fr'), [topic('mois dernier')]);
});

test('Office families, images and explicit extensions produce editable rules', () => {
  assert.deepEqual(smart('Find Word documents related to engineering'), [
    topic('engineering'), { field: 'extension', op: 'equals_any', value: 'doc, docx' },
  ]);
  assert.deepEqual(smart('*.docx about travel'), [topic('travel'), { field: 'extension', op: 'equals', value: 'docx' }]);
  assert.deepEqual(smart('photos last week'), [
    { field: 'extension', op: 'regex', value: IMAGE_EXTENSIONS }, within('7 days'),
  ]);
});

test('Smart supports imported shortcuts and falls back safely on incompatible legacy patterns', () => {
  const it = { ...packs.en, week: 'settimana scorsa', created: 'creati' };
  assert.deepEqual(parseSmart('Roma creati settimana scorsa', 'it', now, { it }).rules, [
    topic('Roma'), within('7 days', 'created'),
  ]);
  const incompatible = { ...it, pdf: '(?<pdf>pdf)' };
  assert.deepEqual(parseSmart('Roma PDF', 'it', now, { it: incompatible }).rules, [topic('Roma PDF')]);
  const empty = { it: { ...it, pdf: '', images: '', month: '', created: '' } };
  assert.deepEqual(parseSmart('', 'it', now, empty).rules, []);
  assert.deepEqual(parseSmart('Roma settimana scorsa', 'it', now, empty).rules, [topic('Roma'), within('7 days')]);
});

const overMB = { field: 'size', op: 'greater', value: '1000000' };
const calendarYear = (year, field = 'created') => [
  { field, op: 'after', value: String(new Date(year, 0, 1).getTime() - 1) },
  { field, op: 'before', value: String(new Date(year + 1, 0, 1).getTime()) },
];

test('Smart extracts the entire PDF request including explicit size, fixed year and conversational wording', () => {
  for (const text of [
    'show me pdf files which were created in 2024 and size is greated than 1 MB',
    'Show me PDF files which were created in 2024 and size is greater than 1 MB.',
    'PDFs created in 2024 and larger than 1MB',
    'Find all PDF files with a size greater than 1 MB and created in 2024',
    'PDFs created in 2024 and size>1MB',
    'PDF files that were created in the year 2024, and whose size is over 1 MB',
  ]) {
    assert.deepEqual(parseSmart(text), { rules: [pdf, overMB, ...calendarYear(2024)], range: undefined }, text);
  }
});

test('Smart recognizes creation years and size comparisons in each built-in language', () => {
  for (const [lang, text] of [
    ['de', 'PDF-Dateien im Jahr 2024 erstellt und größer als 1 MB'],
    ['fr', 'Fichiers PDF créés en 2024 et de plus de 1 Mo'],
    ['es', 'Archivos PDF creados en 2024 y de más de 1 MB'],
    ['tr', '2024 yılında oluşturulan ve 1 MB’den büyük PDF dosyalarını göster'],
  ]) assert.deepEqual(smart(text, lang), [pdf, overMB, ...calendarYear(2024)], text);
});

test('Smart keeps quoted criteria, topic years and conjunctions literal while recognizing timestamp fields', () => {
  assert.deepEqual(smart('PDFs about research and development in 2024'),
    [topic('research and development in 2024'), pdf]);
  assert.deepEqual(smart('PDFs about "created in 2024 and size is greater than 1 MB"'),
    [topic('created in 2024 and size is greater than 1 MB'), pdf]);
  assert.deepEqual(smart('PDFs about travel modified in 2024'),
    [topic('travel'), pdf, ...calendarYear(2024, 'modified')]);
  assert.deepEqual(smart('Find files created in 2024'), calendarYear(2024));
  assert.deepEqual(smart('PDF files created in 2024-06-12'), [topic('created in 2024-06-12'), pdf]);
  assert.deepEqual(smart('PDF files which were created last week and size is under 1 MB'),
    [pdf, { field: 'size', op: 'less', value: '1000000' }, within('7 days', 'created')]);
});

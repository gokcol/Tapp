// Validate syntax and supported constructs, not execution-time/ReDoS safety.
export function validatePattern(pattern, name) {
  if (typeof pattern !== 'string') throw Error(name + ' must be a string');
  if (pattern.length > 200) throw Error(name + ' exceeds 200 characters');
  new RegExp(pattern, 'iu');
  // Language packs do not support lookaround assertions.
  if (pattern.includes('(?=') || pattern.includes('(?!') || pattern.includes('(?<=') || pattern.includes('(?<!')) {
    throw Error(name + ' contains unsupported lookahead/lookbehind');
  }
}

export const IMAGE_EXTENSIONS = '^(jpg|jpeg|png|gif|webp|heic|tiff|svg)$';

export const packs = {
  en: {name:'English',pdf:'\\.?pdfs?',images:'images|photos|pictures',month:'last month',week:'last week|last 7 days',large:'larger than|over',modified:'modified|changed',created:'created'},
  de: {name:'Deutsch',pdf:'\\.?pdf(?:s|-dateien)?',images:'bilder|fotos',month:'letzten monat',week:'letzte woche',large:'größer als|über',modified:'geändert',created:'erstellt'},
  fr: {name:'Français',pdf:'\\.?pdfs?',images:'images|photos',month:'mois dernier',week:'semaine dernière',large:'plus de',modified:'modifiés|modifié',created:'créés|créé'},
  es: {name:'Español',pdf:'\\.?pdfs?',images:'imágenes|fotos',month:'mes pasado',week:'semana pasada',large:'más de',modified:'modificados|modificado',created:'creados|creado'},
  tr: {name:'Türkçe',pdf:'\\.?pdfs?',images:'resimler|fotoğraflar|görseller',month:'geçen ay',week:'geçen hafta|son 7 gün',large:'büyük',modified:'değiştirilen|değiştirilmiş',created:'oluşturulan'},
};

// Match whole terms, including words with accents and combining marks. A JS
// word boundary would split many of the supported languages inside a word.
function term(pattern) {
  return new RegExp('(?:^|[^\\p{L}\\p{M}\\p{N}_.-])(?:' + pattern + ')(?=$|[^\\p{L}\\p{M}\\p{N}_-])', 'iu');
}

// Both typed queries and reusable filters use these local calendar boundaries.
export function relativeDateValue(period, op, now) {
  if (period === 'month') {
    const month = now.getMonth() - (op === 'after' ? 1 : 0);
    const boundary = new Date(now.getFullYear(), month, 1);
    return String(boundary.getTime() - (op === 'after' ? 1 : 0));
  }
  if (op === 'before') return String(now.getTime());
  const start = new Date(now);
  start.setDate(start.getDate() - 7);
  return String(start.getTime() - 1);
}

export function parse(text, language = 'en', now = new Date(), custom = {}) {
  const pack = custom[language] || packs[language] || packs.en;
  const input = text.trim();
  const names = [];
  const unquoted = input.replace(/"([^"]+)"/g, (_, fragment) => {
    names.push(fragment);
    return ' ';
  });

  // Treat a complete filename as a name even when its stem includes a
  // keyword. Requiring a letter after the dot keeps "1.5 MB" and "1.5MB" valid.
  const filename = !names.length && /[^\s*?]\.\p{L}[\p{L}\p{M}\p{N}]*$/u.test(input);
  const query = filename ? '' : unquoted.toLocaleLowerCase(language);
  const has = key => query.trim() && pack[key] && term(pack[key]).test(query);
  const rules = [];
  if (has('pdf')) {
    rules.push({ field: 'extension', op: 'equals', value: 'pdf' });
  } else if (has('images')) {
    rules.push({ field: 'extension', op: 'regex', value: IMAGE_EXTENSIONS });
  }

  const amount = term(String.raw`(\d+(?:[.,]\d+)?)\s*(kb|mb|gb|ko|mo|go)`).exec(query);
  if (amount) {
    const unit = { k: 1000, m: 1e6, g: 1e9 }[amount[2][0]];
    const n = Number(amount[1].replace(',', '.')) * unit;
    rules.push({ field: 'size', op: 'greater', value: String(n) });
  }

  const field = has('created') ? 'created' : 'modified';
  const period = has('month') ? 'month' : has('week') ? 'week' : undefined;
  const range = period && { index: rules.length, period };
  if (period) {
    for (const op of ['after', 'before']) rules.push({ field, op, value: relativeDateValue(period, op, now) });
  }

  const recognized = rules.length > 0;
  if (!recognized && !names.length && input) names.push(input);
  for (const value of names) rules.push({ field: 'name', op: 'contains', value });
  return {
    rules, range,
    notice: recognized ? 'Review the interpreted rules before searching. Some wording may not be understood.' : 'Searching literal filename text.',
  };
}

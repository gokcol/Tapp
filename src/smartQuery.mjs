import { IMAGE_EXTENSIONS, packs, relativeDateValue } from './parser.mjs';

// Interpret only explicit filters. Everything else, including place names,
// remains part of the topic passed to the local document ranker.
const grammar = {
  en: {
    request: '(?:find|show(?: me)?|search for|look for)(?: all)?',
    files: 'documents?|files?|docs', about: 'about|on|related to|relating to|concerning',
    during: '(?:(?:during|over|within|in|from) )?(?:the )?',
    recent: '(?:last|past) (?:N )?U',
    units: ['hours?', 'days?', 'weeks?', 'months?', 'years?'],
    numbers: ['one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'],
    less: 'smaller than|less than|under', greater: 'more than|bigger than|greate[rd] than',
    // Consume connective words only as part of a complete metadata clause.
    dateLead: '(?:and )?(?:(?:which|that) )?(?:(?:were|was|have been|has been) )?',
    sizeLead: '(?:and )?(?:(?:which|that) (?:are|is) )?(?:(?:with|whose) )?' +
      '(?:(?:(?:the|a|their|its) )?(?:file )?size(?:(?: is| of)? |(?=[<>])))?',
    yearAfter: '(?:(?:in|during) (?:the year )?)?',
    modified: 'updated|edited',
  },
  de: {
    request: 'finde|zeige(?: mir)?|suche(?: nach)?',
    files: 'dokumente?|datei(?:en)?', about: 'über|zu|zum thema|zu dem thema',
    during: '(?:(?:in|aus|während|innerhalb) )?(?:den |der |dem |im )?',
    recent: '(?:letzte[nmrs]?|vergangene[nmrs]?) (?:N )?U',
    units: ['stunden?', 'tag(?:e|en)?', 'wochen?', 'monat(?:e|en)?', 'jahr(?:e|en)?'],
    numbers: ['ein[esmnr]?', 'zwei', 'drei', 'vier', 'fünf', 'sechs', 'sieben', 'acht', 'neun', 'zehn'],
    yearAfter: '(?:(?:im jahr|in) )?', yearBefore: '(?:(?:im jahr|in) )?',
    sizeLead: '(?:und )?', dateLead: '(?:und )?',
    less: 'kleiner als|unter', greater: 'mehr als', modified: 'aktualisiert|bearbeitet',
  },
  fr: {
    request: 'trouve[rz]?|affiche[rz]?|cherche[rz]?',
    files: 'documents?|fichiers?', about: 'sur|à propos de|concernant|relatifs? à',
    during: '(?:(?:au cours|lors) des |(?:dans|durant|pendant|depuis) les |depuis |ces |des |les? |la )?',
    recent: '(?:(?:N )?derni(?:er|ère)s?|derni(?:er|ère)s? N) U',
    units: ['heures?', 'jours?', 'semaines?', 'mois', 'ans?|années?'],
    numbers: ['une?', 'deux', 'trois', 'quatre', 'cinq', 'six', 'sept', 'huit', 'neuf', 'dix'],
    yearAfter: 'en ', dateLead: '(?:et )?', sizeLead: '(?:et )?(?:de )?',
    less: 'moins de|plus petits? que', greater: 'plus grands? que',
    created: 'créées?', modified: 'modifiées?|mis à jour',
  },
  es: {
    request: 'buscar?|encuentra|muéstrame',
    files: 'documentos?|archivos?|ficheros?', about: 'sobre|acerca de|relacionados? con',
    during: '(?:(?:de|en|durante) )?(?:los |las |el |la )?',
    recent: 'últim[oa]s? (?:N )?U',
    units: ['horas?', 'días?', 'semanas?', 'mes(?:es)?', 'años?'],
    numbers: ['un[oa]?', 'dos', 'tres', 'cuatro', 'cinco', 'seis', 'siete', 'ocho', 'nueve', 'diez'],
    yearAfter: 'en ', dateLead: '(?:y )?', sizeLead: '(?:y )?(?:de )?',
    less: 'menos de|menor(?:es)? de', greater: 'mayor(?:es)? de',
    created: 'creadas?', modified: 'modificadas?|actualizad[oa]s?',
  },
  tr: {
    files: 'belge(?:ler)?(?:yi|i(?:ni)?)?|(?:dosya|doküman)(?:lar)?(?:yı|ı(?:nı)?)?',
    about: 'hakkında(?:ki)?|ile ilgili|konulu', end: 'bul|göster|ara|listele',
    recent: 'son (?:N )?U(?: (?:içinde|içerisinde)(?:ki)?)?',
    units: ['saat(?:te(?:ki)?|lik)?', 'gün(?:de(?:ki)?|lük)?', 'hafta(?:da(?:ki)?|lık)?',
      'ay(?:da(?:ki)?|lık)?', 'yıl(?:da(?:ki)?|lık)?|sene(?:de(?:ki)?)?'],
    numbers: ['bir', 'iki', 'üç', 'dört', 'beş', 'altı', 'yedi', 'sekiz', 'dokuz', 'on'],
    yearBefore: '', yearSuffix: "(?: yılında|['’](?:de|da|te|ta))?", dateLead: '(?:ve )?', sizeLead: '(?:ve )?',
    less: 'küçük', greater: 'fazla', modified: 'güncellenen|düzenlenen',
  },
};

const timeUnits = ['hours', 'days', 'weeks', 'months', 'years'];
const bytes = { k: 1e3, m: 1e6, g: 1e9, t: 1e12 };
const office = { word: 'doc, docx', excel: 'xls, xlsx, xlsm', powerpoint: 'ppt, pptx, pps, ppsx' };
const formats = 'docx|xlsx|xlsm|pptx|ppsx|rtf|epub|eml|msg|odt|ods|odp|csv|tsv|txt|markdown|html|xml|json|zip';
const alternatives = (...parts) => '(?:' + parts.filter(Boolean).join('|') + ')';
const whole = pattern => new RegExp('(?:^|[ ,;])(?:' + pattern + ')(?=$|[ ,;!?]|\\.(?: |$))', 'iu');
const exactly = pattern => new RegExp('^(?:' + pattern + ')$', 'iu');

function compile(lang, pack) {
  const g = grammar[lang] ?? {};
  const created = alternatives(pack.created, g.created);
  const field = alternatives(created, pack.modified, g.modified);
  const fieldLead = g.dateLead ?? '';
  // A bare year can be part of a topic. Require an explicit timestamp field.
  const year = '(?<year>[1-9][0-9]{3})';
  const timestamp = '(?<field>' + field + ')';
  const calendar = [];
  if (g.yearAfter !== undefined) calendar.push(whole(fieldLead + timestamp + ' ' + g.yearAfter + year));
  if (g.yearBefore !== undefined) {
    calendar.push(whole(fieldLead + g.yearBefore + year + (g.yearSuffix ?? '') + ' ' + timestamp));
  }
  const periods = [pack.month, pack.week];
  if (g.recent) {
    const n = alternatives('\\d{1,4}', ...g.numbers);
    const u = alternatives(...g.units);
    periods.push(g.recent.replaceAll('N', n).replace('U', u));
    if (lang === 'fr') periods.push('depuis ' + n + ' ' + u);
  }
  const period = alternatives(...periods);
  const size = '(?<number>\\d{1,12}(?:[.,]\\d{1,3})?) ?(?<unit>[kmgt][bo])';
  const comparison = '(?:(?<less>' + alternatives('<', g.less) + ')|' +
    alternatives('>', pack.large, g.greater) + ')';
  const type = alternatives('(?<pdf>' + pack.pdf + ')', '(?<image>' + pack.images + ')',
    '(?:\\*?\\.)?(?<ext>pdf|' + formats + ')', '(?<app>word|excel|powerpoint)');
  const file = g.files ? alternatives(g.files) : null;
  return {
    calendar,
    date: whole('(?:' + fieldLead + '(?<before>' + field + ') )?' + (g.during ?? '') +
      '(?<period>' + period + ')(?: (?<after>' + field + '))?'),
    created: exactly(created), month: exactly(pack.month), week: exactly(pack.week),
    numbers: g.numbers?.map(exactly), units: g.units?.map(exactly),
    size: whole((g.sizeLead ?? '') + (lang === 'tr'
      ? size + "(?:['’]?(?:den|dan|ten|tan))? " + comparison : comparison + ' ?' + size)),
    format: whole(file ? '(?:(?<prefix>' + file + ') )?' + type + '(?:[ -](?<suffix>' + file + '))?' : type),
    request: g.request && new RegExp('^(?:' + g.request + ') ', 'iu'),
    commandOnly: (g.request || g.end) && exactly(alternatives(g.request, g.end)),
    subject: g.about && new RegExp('^(?:' + file + ' )?(?:' + g.about + ') ', 'iu'),
    topicEnds: g.about && !g.end ? new RegExp('(?:^| )(?:' + g.about + ')$', 'iu') : undefined,
    fileOnly: file && exactly(file),
    tail: g.end && new RegExp(' (?:' + g.end + ')$', 'iu'),
    ending: g.end && new RegExp(' (?:' + g.about + ')(?: ' + file + ')?$', 'iu'),
  };
}

// Compile lazily. Other scopes never need these patterns, and a replacement
// language pack invalidates only the grammar derived from that object.
const compiled = new WeakMap();
function grammarFor(language, custom) {
  const source = Object.hasOwn(custom, language) ? custom : packs;
  const pack = Object.hasOwn(source, language) ? source[language] : null;
  if (!pack || typeof pack !== 'object') return;
  if (compiled.get(pack)?.language === language) return compiled.get(pack).locale;
  let locale;
  try {
    // Unlike Name, Smart joins shortcuts in one pattern. Ignore empty
    // shortcuts and fall back to the whole topic on conflicting group names.
    const shortcuts = {};
    for (const key of ['created', 'modified', 'month', 'week', 'large', 'pdf', 'images']) {
      shortcuts[key] = !pack[key] || exactly(pack[key]).test('') ? '(?!)' : pack[key];
    }
    locale = compile(language, shortcuts);
  } catch { /* The original topic is still usable. */ }
  compiled.set(pack, { language, locale });
  return locale;
}

export function parseSmart(text, language = 'en', now = new Date(), custom = {}) {
  const locale = grammarFor(language, custom);
  if (!locale || text.length > 4096) {
    const value = text.trim();
    return { rules: value ? [{ field: 'content', op: 'smart', value }] : [], range: undefined };
  }
  const literals = [];
  // Protect quoted text, including unfinished quotes during live previews.
  let topic = text.trim().replace(/"((?:\\.|[^"\\])*)"?|“([^”]*)”?|„([^“]*)“?|«([^»]*)»?|\uFFFC/gu,
    (raw, plain, curly, german, french) => {
      literals.push(plain?.replace(/\\(["\\])/gu, '$1') ?? curly ?? german ?? french ?? raw);
      return '\uFFFC';
    }).replace(/\s+/gu, ' ');
  const rules = [];
  let monthField;
  // Match whole phrases, retaining original case and accents in the topic.
  function take(pattern, consume = () => true) {
    if (!pattern) return;
    // ECMAScript Unicode /i does not pair Turkish dotted and dotless I.
    // Both substitutions preserve UTF-16 offsets in the original text.
    const normalized = language === 'tr' ? topic.replaceAll('İ', 'i').replaceAll('I', 'ı') : topic;
    const match = pattern.exec(normalized);
    if (!match || !consume(match, normalized)) return;
    topic = (topic.slice(0, match.index) + ' ' + topic.slice(match.index + match[0].length))
      .replace(/ +/g, ' ').trim();
    return true;
  }

  take(locale.size, ({ groups: { number, unit, less } }) => {
    const value = Math.round(Number(number.replace(',', '.')) * bytes[unit[0].toLowerCase()]);
    if (!Number.isSafeInteger(value)) return false;
    rules.push({ field: 'size', op: less ? 'less' : 'greater', value: String(value) });
    return true;
  });
  const fixedYear = locale.calendar.some(pattern => take(pattern, ({ groups }) => {
    const field = locale.created.test(groups.field) ? 'created' : 'modified';
    const year = Number(groups.year);
    // "after" is strict. Include midnight on Jan 1 in the local time zone.
    rules.push(
      { field, op: 'after', value: String(new Date(year, 0, 1).getTime() - 1) },
      { field, op: 'before', value: String(new Date(year + 1, 0, 1).getTime()) },
    );
    return true;
  }));
  if (!fixedYear) take(locale.date, (match, input) => {
    const { before, after, period } = match.groups;
    if (!before && !after && locale.topicEnds?.test(input.slice(0, match.index).trim())) return false;
    const field = locale.created.test(before ?? after ?? '') ? 'created' : 'modified';
    if (locale.month.test(period)) {
      monthField = field;
      return true;
    }
    if (locale.week.test(period)) {
      rules.push({ field, op: 'within', value: '7 days' });
      return true;
    }
    if (!locale.units) return false;
    const words = period.split(' ');
    const unit = timeUnits[locale.units.findIndex(re => words.some(word => re.test(word)))];
    const number = words.find(word => /^\d+$/.test(word));
    const count = number ? Number(number) :
      locale.numbers.findIndex(re => words.some(word => re.test(word))) + 1 || 1;
    if (!unit || count < 1 || count > 1000) return false;
    rules.push({ field, op: 'within', value: count + ' ' + unit });
    return true;
  });
  take(locale.format, (match, input) => {
    const { pdf, image, ext, app, prefix, suffix } = match.groups;
    const start = input.slice(0, match.index).trim();
    const end = input.slice(match.index + match[0].length).trim();
    // "ZIP code", "word count", and "documents about PDF" are topics.
    if (locale.topicEnds?.test(start)) return false;
    if (!prefix && !suffix) {
      if (app) return false;
      if ((ext || /^pdf$/iu.test(pdf)) && !match[0].includes('.') && end &&
          !locale.subject?.test(end) && !/^[.!?]$/.test(end)) return false;
    }
    const type = image ? { op: 'regex', value: IMAGE_EXTENSIONS }
      : app ? { op: 'equals_any', value: office[app.toLowerCase()] }
      : { op: 'equals', value: pdf ? 'pdf' : ext.toLowerCase() };
    rules.unshift({ field: 'extension', ...type });
    return true;
  });
  const hasFilter = !!(monthField || rules.length);
  if (hasFilter) topic = topic.replace(/^[ ,;]+|[ ,;.!?]+$/g, '');
  if (hasFilter) take(locale.commandOnly);
  take(locale.request);
  take(locale.tail);
  take(locale.subject);
  take(locale.ending);
  if (hasFilter) take(locale.fileOnly);
  let literal = 0;
  topic = topic.replace(/\uFFFC/gu, () => literals[literal++]).trim();
  if (topic) rules.unshift({ field: 'content', op: 'smart', value: topic });
  // Preserve calendar boundaries so a saved filter recomputes last month.
  const range = monthField ? { index: rules.length, period: 'month' } : undefined;
  if (monthField) {
    for (const op of ['after', 'before']) {
      rules.push({ field: monthField, op, value: relativeDateValue('month', op, now) });
    }
  }
  return { rules, range };
}

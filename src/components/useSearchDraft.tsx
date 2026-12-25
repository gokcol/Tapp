import { useMemo, useState } from 'react';
import { parseSmart } from '../smartQuery.mjs';
import { packs, parse, validatePattern } from '../parser.mjs';
import { uniqueFolders } from '../locations.mjs';
import { Rule, presets } from './SearchTools';
import {
  additionalRules, CustomFilter, FilterRule, isBound, isContentField, nameKey, resolveRule,
  ruleDefaults, ruleTemplates, searchRules, scopeRule, searchScopes, validCustomFilter, validFilterRule, validRule,
} from '../filterRules';

const defaults = {
  language: 'en', mode: 'hybrid', ...ruleDefaults,
};
type Options = typeof defaults;
export type SearchRecipe = { roots: string[]; text: string; manual: FilterRule[]; options: Options };
type Language = { name: string; code: string; [key: string]: string };
const FILTER_KEY = 'myfind-custom-filters';
type Saved = {
  name: string; roots: string[]; rules: Rule[];
  text?: string; manual?: FilterRule[]; options?: Options;
};

function readLocal<T>(key: string, fallback: T): T {
  try {
    const value = JSON.parse(localStorage.getItem(key) || 'null');
    if (value && typeof value === 'object' && Array.isArray(value) === Array.isArray(fallback)) return value;
  } catch { /* Ignore broken local data. */ }
  return fallback;
}

function validPack(pack: Language) {
  if (!pack || typeof pack.code !== 'string' || !/^[a-z]{2,3}$/.test(pack.code) || typeof pack.name !== 'string' || !pack.name.trim()) {
    throw Error('Pack needs code and name');
  }
  for (const key of ['pdf', 'images', 'month', 'week', 'large', 'modified', 'created']) {
    validatePattern(pack[key], key);
  }
  return pack;
}

function loadLanguages() {
  const stored = readLocal<Record<string, Language>>('myfind-languages', {});
  const valid: Record<string, Language> = {};
  for (const pack of Object.values(stored)) {
    try { valid[pack.code] = validPack(pack); } catch { /* Keep other languages available. */ }
  }
  return valid;
}

export function useSearchDraft(
  roots: string[], persist: (key: string, value: unknown) => void, notify: (message: string) => void,
) {
  const [saved, setSaved] = useState(() => readLocal<Saved[]>('myfind-saved', []).filter(s =>
    s && typeof s.name === 'string' && uniqueFolders(s.roots).length && Array.isArray(s.rules) && s.rules.every(validRule)));
  const [custom, setCustom] = useState(loadLanguages);
  const [filters, setFilters] = useState(() => readLocal<CustomFilter[]>(FILTER_KEY, [])
    .map(item => ({ ...ruleDefaults, ...item })).filter(validCustomFilter));
  const [text, updateText] = useState('');
  const [referenceTime, setReferenceTime] = useState(() => new Date());
  const setText = (value: string) => {
    updateText(value);
    setReferenceTime(new Date());
  };
  const [options, setOptions] = useState(defaults);
  const [manual, setManual] = useState<FilterRule[]>([]);
  const [advanced, setAdvanced] = useState(false);
  const { language, mode, ...ruleOptions } = options;
  const { scope, any, hidden, packages, sensitive, depth, diacritics, trash, folderSizes, limit } = ruleOptions;
  const languages = { ...packs, ...custom };

  // Derive the preview and the request from the same snapshot. Toggling the
  // editor or receiving a batch of results must never re-interpret the query.
  function interpret(now: Date) {
    // A content phrase can itself be a filename, date or search expression.
    // Keep it literal, including quotes and spaces, even in combined scope.
    const { rules: inferred, range } = scope === 'name' ? parse(text, language, now, custom) :
      scope === 'smart' ? parseSmart(text, language, now, custom) : {
      rules: text.trim() ? [scopeRule(scope, text)] : [], range: undefined,
    };
    const templates = [...ruleTemplates(inferred, range), ...manual];
    const rules: Rule[] = [...inferred, ...manual.map(rule => resolveRule(rule, now))];
    return { inferred, templates, rules };
  }
  const { inferred, templates, rules } = useMemo(() => interpret(referenceTime),
    [text, scope, language, custom, manual, referenceTime]);
  const contentSearch = isContentField(scope) || rules.some(rule => isContentField(rule.field));
  const query = {
    roots, rules: searchRules(rules, referenceTime), mode: folderSizes ? 'thorough' : contentSearch && mode === 'fast' ? 'hybrid' : mode, language,
    any, hidden, packages, case_sensitive: sensitive, max_depth: depth,
    diacritics_sensitive: diacritics, include_trash: trash, calculate_folder_sizes: folderSizes, result_limit: limit,
  };
  function forRun() {
    if (!templates.some(rule => rule === 'week' || isBound(rule) || rule.op === 'within')) return query;
    const now = new Date();
    setReferenceTime(now);
    return { ...query, rules: searchRules(interpret(now).rules, now) };
  }
  const modifiers = [
    any && 'Match any', hidden && 'Hidden items', packages && 'Package contents',
    sensitive && 'Case sensitive', depth !== defaults.depth && 'Depth ' + depth,
    !diacritics && 'Ignore accents', trash && 'Include trash', folderSizes && 'Folder sizes',
    limit !== defaults.limit && 'Limit ' + limit.toLocaleString(),
  ].filter(Boolean);
  const hasCriteria = !!(text || rules.length || modifiers.length);

  const changeOption = <K extends keyof Options,>(key: K) => (value: Options[K]) =>
    setOptions(current => ({ ...current, [key]: value }));

  function editRules(update: (list: Rule[]) => Rule[]) {
    const updated = update(rules);
    // The editor replaces only changed rules. Preserve relative boundaries
    // when an unrelated rule changes or is removed.
    const sources = new Map(rules.map((rule, index) => [rule, templates[index]]));
    const next = updated.map(rule => sources.get(rule) ?? rule);
    if (inferred.every((rule, i) => rule === updated[i])) {
      setManual(next.slice(inferred.length));
    } else {
      // An edited interpretation becomes an explicit set of filters. Otherwise
      // the old text would silently re-create a changed or removed rule.
      setText('');
      setManual(next);
    }
  }

  function presetIndex(id: string) {
    if (id === 'week') return templates.indexOf('week');
    const expected = presets.find(p => p.id === id)?.rule();
    if (!expected) return -1;
    return rules.findIndex(r => r.field === expected.field && r.op === expected.op && r.value === expected.value);
  }

  function addPreset(id: string, toggle = false) {
    const preset = presets.find(p => p.id === id);
    if (!preset) return;
    const duplicate = presetIndex(id);
    if (duplicate >= 0) {
      if (toggle) editRules(list => list.filter((_, i) => i !== duplicate));
      else notify(preset.name + ' is already applied.');
      return;
    }
    if (id === 'week') {
      setReferenceTime(new Date());
      setManual(current => [...current, 'week']);
      return;
    }
    const next = preset.rule();
    // Two mutually exclusive extension presets would always return zero in ALL mode.
    const replace = !any && next.field === 'extension' ? rules.findIndex(rule =>
      rule.field === 'extension' && presets.some(p => {
        const candidate = p.rule();
        return candidate.field === rule.field && candidate.op === rule.op && candidate.value === rule.value;
      })) : -1;
    if (replace >= 0) editRules(list => list.map((rule, i) => i === replace ? next : rule));
    else setManual(current => [...current, next]);
  }

  function clear() {
    setText('');
    setManual([]);
    setOptions({ ...defaults, language, mode });
    setAdvanced(false);
  }

  async function importPack(event: React.ChangeEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    try {
      const file = input.files?.[0];
      if (!file) return;
      const pack = validPack(JSON.parse(await file.text()));
      const next = { ...custom, [pack.code]: pack };
      setCustom(next);
      changeOption('language')(pack.code);
      notify('Language pack imported');
      persist('myfind-languages', next);
    } catch (error) { notify(String(error)); }
    finally { input.value = ''; }
  }

  function updateSaved(next: Saved[]) {
    setSaved(next);
    persist('myfind-saved', next);
  }

  function updateFilters(next: CustomFilter[], message: string) {
    setFilters(next);
    notify(message);
    persist(FILTER_KEY, next);
  }

  const currentFilter = { rules: templates, ...ruleOptions };
  function saveFilter(name: string) {
    const next = { name: name.trim(), ...currentFilter };
    if (!validCustomFilter(next)) return;
    const index = filters.findIndex(f => nameKey(f.name) === nameKey(name));
    const list = [...filters];
    if (index < 0) list.push(next);
    else list[index] = next;
    updateFilters(list, 'Saved filter “' + next.name + '”');
  }

  function applyFilter(filter: CustomFilter, add: boolean) {
    if (add) {
      // The current query keeps interpreting as the user types. A filter
      // contributes explicit, editable rules independent of the language.
      setManual([...manual, ...additionalRules(templates, filter.rules)]);
      setReferenceTime(new Date());
    } else {
      setText('');
      setManual(filter.rules);
    }
    const { name: _name, rules: _rules, ...savedOptions } = filter;
    // Adding a filter must not reinterpret text already in the search box.
    setOptions({ ...savedOptions, language, mode, scope: add && text ? scope : filter.scope });
    setAdvanced(false);
    notify('Applied “' + filter.name + '” · Press Enter to search');
  }

  function restore(search: Saved) {
    // 1.0 saved only a name and the evaluated rules. Never interpret that label.
    const opts = { ...defaults, ...search.options };
    if (!Object.hasOwn(searchScopes, opts.scope)) opts.scope = defaults.scope;
    if (Object.hasOwn(languages, opts.language) && typeof search.text === 'string' &&
        Array.isArray(search.manual) && search.manual.every(validFilterRule)) {
      setText(search.text);
      setManual(search.manual);
    } else {
      setText('');
      setManual(search.rules);
      opts.language = defaults.language;
    }
    if (!['hybrid', 'fast', 'thorough', 'local'].includes(opts.mode)) opts.mode = defaults.mode;
    setOptions(opts);
    setAdvanced(false);
  }

  // Retain the editable inputs so replay resolves relative dates at search time.
  function restoreRecipe(recipe: SearchRecipe) {
    setText(recipe.text);
    setManual(recipe.manual);
    setOptions(recipe.options);
    setAdvanced(false);
  }

  const recipe: SearchRecipe = { roots, text, manual, options };
  return {
    recipe, restoreRecipe,
    text, setText, languages, importPack, query, forRun, advanced, setAdvanced, modifiers, hasCriteria, addPreset, presetIndex, clear,
    scope, setScope: changeOption('scope'), contentSearch,
    mode: query.mode, setMode: changeOption('mode'), language, setLanguage: changeOption('language'),
    editor: {
      rules, setRules: editRules, advanced, setAdvanced, templates, scope,
      any, setAny: changeOption('any'), hidden, setHidden: changeOption('hidden'),
      packages, setPackages: changeOption('packages'), sensitive, setSensitive: changeOption('sensitive'),
      depth, setDepth: changeOption('depth'),
      diacritics, setDiacritics: changeOption('diacritics'), trash, setTrash: changeOption('trash'),
      folderSizes, setFolderSizes: changeOption('folderSizes'), limit, setLimit: changeOption('limit'),
    },
    saved, restore,
    filters, currentFilter, saveFilter, applyFilter,
    deleteFilter: (filter: CustomFilter) => updateFilters(filters.filter(f => f !== filter), 'Removed filter “' + filter.name + '”'),
    save: (name: string) => updateSaved([...saved, { name, roots, rules, text, manual, options }]),
    remove: (index: number) => updateSaved(saved.filter((_, i) => index !== i)),
  };
}

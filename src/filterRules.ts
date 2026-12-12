import { relativeDateValue } from './parser.mjs';
import type { Rule } from './components/SearchTools';

// Relative dates are stored as instructions. Absolute dates entered in the
// editor remain ordinary timestamp rules. 'week' is the 1.0 preview shortcut.
type RelativeBound = { field: string; op: string; period: 'week' | 'month' };
export type FilterRule = Rule | RelativeBound | 'week';
export const searchScopes = { name: 'Name', content: 'Content', name_or_content: 'Name + Content', meaning: 'Meaning', expression: 'Expression', smart: 'Smart' };
export const contentFormats = 'PDF, Word, text, Markdown, CSV, Excel, PowerPoint, OpenDocument, HTML, XML, RTF, EPUB, EML, MSG and ZIP';
export type SearchScope = keyof typeof searchScopes;

export function isContentField(field: string) {
  return field === 'content' || field === 'name_or_content' || field === 'meaning' || field === 'expression' || field === 'smart';
}

export const expressionHelp = 'Use AND, OR, NOT and parentheses. Quote phrases. Use NEAR/10 for up to ten words between terms, in either order.';

export function scopeRule(scope: SearchScope, value: string): Rule {
  if (scope === 'smart') return { field: 'content', op: 'smart', value };
  if (scope === 'expression' || scope === 'meaning') {
    return { field: 'content', op: scope === 'expression' ? 'expression' : 'semantic', value };
  }
  return { field: scope, op: 'contains', value };
}

export type RuleOptions = {
  scope: SearchScope;
  any: boolean; sensitive: boolean; hidden: boolean; packages: boolean; depth: number;
  diacritics: boolean; trash: boolean; folderSizes: boolean; limit: number;
};
export const ruleDefaults: RuleOptions = {
  scope: 'name', any: false, sensitive: false, hidden: false, packages: false, depth: 100,
  diacritics: true, trash: false, folderSizes: false, limit: 50_000,
};
export type CustomFilter = RuleOptions & { name: string; rules: FilterRule[] };

export function nameKey(name: string) {
  return name.trim().normalize('NFC').toLowerCase();
}

export function validRule(rule: Rule) {
  return !!rule && [rule.field, rule.op, rule.value].every(v => typeof v === 'string');
}

export function isBound(rule: FilterRule): rule is RelativeBound {
  return !!rule && typeof rule === 'object' && 'period' in rule &&
    (rule.period === 'week' || rule.period === 'month') && ['created', 'modified'].includes(rule.field) &&
    (rule.op === 'after' || rule.op === 'before');
}

export function validFilterRule(rule: FilterRule) {
  return rule === 'week' || isBound(rule) || validRule(rule);
}

export function validCustomFilter(filter: CustomFilter) {
  return filter && typeof filter.name === 'string' && filter.name.trim() &&
    Object.hasOwn(searchScopes, filter.scope) &&
    Array.isArray(filter.rules) && filter.rules.length > 0 && filter.rules.every(validFilterRule) &&
    [filter.any, filter.hidden, filter.packages, filter.sensitive, filter.diacritics, filter.trash,
      filter.folderSizes].every(v => typeof v === 'boolean') &&
    Number.isInteger(filter.limit) && filter.limit >= 1 && filter.limit <= 50_000 &&
    Number.isInteger(filter.depth) && filter.depth >= 1 && filter.depth <= 1000;
}

// Keep "within" as one rule even under Match any. A pair of independent
// lower/upper bounds joined with OR would match almost every timestamp.
export function rollingWindow(value: string, now: Date) {
  const parts = /^(\d{1,4}) (hours|days|weeks|months|years)$/.exec(value);
  if (!parts) return null;
  const count = Number(parts[1]);
  if (count < 1 || count > 1000) return null;
  const start = new Date(now);
  switch (parts[2]) {
    case 'hours': start.setTime(start.getTime() - count * 3600000); break;
    case 'days': start.setDate(start.getDate() - count); break;
    case 'weeks': start.setDate(start.getDate() - 7 * count); break;
    case 'months':
    case 'years': {
      // Clamp March 31 to the last day of February and handle leap years.
      const months = parts[2] === 'years' ? 12 * count : count;
      start.setMonth(start.getMonth() - months, 1);
      const last = new Date(start.getFullYear(), start.getMonth() + 1, 0).getDate();
      start.setDate(Math.min(now.getDate(), last));
      break;
    }
  }
  return start.getTime() + ',' + now.getTime();
}

export function searchRules(rules: Rule[], now: Date) {
  return rules.map(rule => rule.op === 'within'
    ? { ...rule, value: rollingWindow(rule.value, now) ?? '' }
    : rule);
}

export function ruleTemplates(rules: Rule[], range?: { index: number; period: string }): FilterRule[] {
  if (!range) return rules;
  return rules.map((rule, index) => {
    if (index !== range.index && index !== range.index + 1) return rule;
    return { field: rule.field, op: rule.op, period: range.period === 'month' ? 'month' : 'week' };
  });
}

export function intervalAt(templates: FilterRule[], i: number) {
  const start = templates[i], end = templates[i + 1];
  if (isBound(start) && start.op === 'after' && isBound(end) && end.op === 'before' &&
      start.period === end.period && start.field === end.field) {
    return start.period === 'week' ? 'in the last 7 days' : 'last month';
  }
}

export function resolveRule(template: FilterRule, now: Date): Rule {
  if (template === 'week') return { field: 'modified', op: 'after', value: relativeDateValue('week', 'after', now) };
  if (!isBound(template)) return template;
  const { field, op, period } = template;
  return { field, op, value: relativeDateValue(period, op, now) };
}

// Exact duplicates add no information to either ALL or ANY. Compare templates
// so a chosen date and a rolling boundary never get merged by coincidence.
export function additionalRules(current: FilterRule[], incoming: FilterRule[]) {
  const key = (rule: FilterRule) => rule === 'week' ? rule :
    JSON.stringify([rule.field, rule.op, isBound(rule) ? rule.period : null, 'value' in rule ? rule.value : null]);
  const seen = new Set(current.map(key));
  return incoming.filter(rule => {
    const id = key(rule);
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

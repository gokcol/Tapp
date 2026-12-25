import React, { useId, useLayoutEffect, useRef, useState } from 'react';
import { ChevronDown, Info, ListFilterPlus, Plus, X } from 'lucide-react';
import { IMAGE_EXTENSIONS } from '../parser.mjs';
import { contentFormats, expressionHelp, scopeRule, FilterRule, intervalAt, isContentField, type SearchScope } from '../filterRules';
import type { Rule } from './SearchTools';

type Props = {
  scope: SearchScope;
  rules: Rule[];
  templates: FilterRule[];
  onSaveFilter: () => void;
  setRules: (fn: (r: Rule[]) => Rule[]) => void;
  any: boolean;
  setAny: (v: boolean) => void;
  advanced: boolean;
  setAdvanced: (v: boolean) => void;
  hidden: boolean;
  setHidden: (v: boolean) => void;
  packages: boolean;
  setPackages: (v: boolean) => void;
  sensitive: boolean;
  setSensitive: (v: boolean) => void;
  diacritics: boolean;
  setDiacritics: (v: boolean) => void;
  trash: boolean;
  setTrash: (v: boolean) => void;
  folderSizes: boolean;
  setFolderSizes: (v: boolean) => void;
  depth: number;
  setDepth: (v: number) => void;
  limit: number;
  setLimit: (v: number) => void;
};

const fields: Record<string, string> = {
  name: 'Name', content: 'Text content', name_or_content: 'Name or content',
  stem: 'Name without extension', extension: 'Extension', folder: 'Folder names',
  path: 'Path', kind: 'Kind', category: 'Category', size: 'Size',
  modified: 'Modified', created: 'Created', accessed: 'Accessed',
};
const dateFields = ['modified', 'created', 'accessed'];
const kinds: Record<string, string> = { file: 'File', folder: 'Folder', symlink: 'Symbolic link' };
const categories: Record<string, string> = {
  image: 'Image', video: 'Video', audio: 'Audio', document: 'Document', spreadsheet: 'Spreadsheet',
  presentation: 'Presentation', archive: 'Archive', code: 'Code', other: 'Other',
};
const textOps = {
  contains: 'contains phrase', not_contains: 'excludes', contains_all: 'has all fragments', words: 'has all whole words',
  contains_any: 'contains any of', equals: 'is', equals_any: 'is any of', starts: 'starts with',
  starts_any: 'starts with any of', ends: 'ends with', ends_any: 'ends with any of',
  glob: 'matches wildcard', regex: 'matches regex', not_regex: 'excludes regex',
};
const combinedOps = {
  contains: textOps.contains, contains_all: textOps.contains_all, words: textOps.words,
  contains_any: textOps.contains_any, regex: textOps.regex,
};
const contentOps = { ...combinedOps, expression: 'matches expression', semantic: 'is related to', smart: 'matches topic', not_contains: textOps.not_contains, not_regex: textOps.not_regex };
const sizeUnits: Record<string, number> = { B: 1, KB: 1e3, MB: 1e6, GB: 1e9, TB: 1e12 };
const timeUnits = ['hours', 'days', 'weeks', 'months', 'years'];

function operators(rule: Rule): Record<string, string> {
  if (rule.field === 'name_or_content') return combinedOps;
  if (rule.field === 'content') return contentOps;
  if (dateFields.includes(rule.field)) return { after: 'after', before: 'before', within: 'in the last', equals: 'is exactly' };
  if (rule.field === 'size') return { greater: 'larger than', less: 'smaller than', equals: 'is exactly' };
  if (rule.field === 'category') return { equals: 'is' };
  return textOps;
}

function guidance({ field, op }: Rule): string {
  if (op === 'within') return 'This period moves forward each time you search. Enter a number from 1 to 1,000.';
  if (dateFields.includes(field)) return op === 'equals'
    ? 'Matches the exact local time. Use after and before to cover a full day.'
    : 'Choose a local date and time. Shortcuts set the time to midnight.';
  if (op === 'expression') return expressionHelp;
  if (op === 'smart') return 'Rank by keywords and related concepts. Import an offline model in Index & OCR to add semantic matches.';
  if (op === 'semantic') return 'Find related passages using the local multilingual model. Install the pack under Index & OCR.';
  if (op === 'contains_all') return 'Separate fragments with spaces. Each can appear anywhere, even inside a word.';
  if (op === 'words') return 'Separate words with spaces. All must appear as whole words, in any order.';
  if (op.endsWith('_any')) return field === 'extension'
    ? 'Separate extensions with commas and omit the dots. Try pdf, docx, txt.'
    : 'Separate alternatives with commas. Try invoice, annual report, budget.';
  if (op === 'glob') return 'Use * for any number of characters and ? for a single character.';
  if (op === 'regex' || op === 'not_regex') return 'Use a regular expression without surrounding slashes. ^ matches the start and $ the end.';
  if (field === 'name_or_content') return 'Checks the name first, then reads text in ' + contentFormats + ' files if needed.';
  if (field === 'content') return (op === 'not_contains' ? 'Exclude this phrase from ' : 'Find this phrase in ') +
    contentFormats + ' files. Use Local for indexed text.';
  if (field === 'stem') return 'Matches the name without its final extension. For report.pdf, enter report.';
  if (field === 'folder') return 'Search the names of containing folders. Use Path to include the item name.';
  if (field === 'path') return 'Search the full path, including the item name.';
  if (field === 'extension' && op === 'equals') return 'Use an extension without a dot. A blank value matches items with no extension.';
  if (field === 'extension') return 'Enter the extension without a dot, such as pdf.';
  if (field === 'category') return 'Categories group files by extension.';
  if (field === 'kind') return 'Choose a file, folder or symbolic link.';
  if (field === 'size') return 'Choose a unit for the size. Turn on Calculate folder sizes to count files inside folders.';
  return 'Matches the name including its extension. Use Name without extension to skip the suffix.';
}

function placeholder({ field, op }: Rule) {
  if (op.endsWith('_any')) return field === 'extension' ? 'pdf, docx, txt' : 'invoice, annual report';
  if (op === 'contains_all' || op === 'words') return 'annual report';
  if (op === 'glob') return field === 'extension' ? 'doc*' : '*report*';
  if (op === 'regex' || op === 'not_regex') return 'Regular expression';
  if (op === 'expression') return '(invoice OR receipt) AND tax';
  if (isContentField(field)) return 'Enter a phrase';
  if (field === 'extension' && op === 'equals') return 'No extension';
  return field === 'extension' ? 'pdf' : field === 'path' ? 'Path' : field === 'folder' ? 'Folder name' : 'File or folder name';
}

// Versions before this editor allowed both sets of comparison names for dates and sizes.
function displayOp({ field, op }: Rule): string {
  if (dateFields.includes(field)) return op === 'greater' ? 'after' : op === 'less' ? 'before' : op;
  if (field === 'size') return op === 'after' ? 'greater' : op === 'before' ? 'less' : op;
  return op;
}

function formatDateForInput(value: string): string {
  if (!value) return '';
  const date = new Date(Number(value));
  if (!Number.isFinite(date.getTime())) return '';
  const iso = new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString();
  return iso.slice(0, date.getMilliseconds() ? 23 : date.getSeconds() ? 19 : 16);
}

function sizeUnit(value: string): string {
  return Object.keys(sizeUnits).reverse().find(unit => Number(value) >= sizeUnits[unit]) ?? 'B';
}

function SizeValue({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  // Keep the chosen unit stable while editing. The saved rule and IPC always use bytes.
  const [unit, setUnit] = useState(() => sizeUnit(value));
  const amount = value ? String(Number(value) / sizeUnits[unit]) : '';
  function update(number: string, newUnit: string) {
    const bytes = Number(number) * sizeUnits[newUnit];
    onChange(number && Number.isFinite(bytes) ? String(Number(bytes.toPrecision(15))) : '');
  }
  return <div className="rule-size">
    <input aria-label="Value" placeholder="Size" type="number" min="0" step="any" value={amount}
      onChange={e => update(e.target.value, unit)} />
    <select aria-label="Size unit" value={unit} onChange={e => {
      setUnit(e.target.value);
      update(amount, e.target.value);
    }}>
      {Object.keys(sizeUnits).map(name => <option key={name}>{name}</option>)}
    </select>
  </div>;
}

function PositiveNumber({ label, value, max, onChange }: {
  label: string; value: number; max: number; onChange: (value: number) => void;
}) {
  // Let the user erase a number before typing its replacement. Blurring an
  // empty field restores its last valid value.
  const [empty, setEmpty] = useState(false);
  return <input aria-label={label} type="number" min="1" max={max} step="1" value={empty ? '' : value}
    onBlur={() => setEmpty(false)} onChange={event => {
      const raw = event.target.value;
      setEmpty(!raw);
      if (raw) onChange(Math.min(max, Math.max(1, Math.trunc(Number(raw)))));
    }} />;
}

function PeriodValue({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [amount, unit] = value.split(' ');
  return <div className="rule-period">
    <PositiveNumber label="Value" max={1000} value={Number(amount)} onChange={n => onChange(n + ' ' + unit)} />
    <select aria-label="Time unit" value={unit} onChange={e => onChange(amount + ' ' + e.target.value)}>
      {timeUnits.map(key => <option key={key} value={key}>{amount === '1' ? key.slice(0, -1) : key}</option>)}
    </select>
  </div>;
}

function RuleValue({ rule, onChange }: { rule: Rule; onChange: (value: string) => void }) {
  const { field, value, op } = rule;
  if (dateFields.includes(field)) {
    if (op === 'within') return <PeriodValue value={value} onChange={onChange} />;
    return <input aria-label="Date" type="datetime-local" step="any" value={formatDateForInput(value)}
      onChange={e => onChange(e.target.value ? String(new Date(e.target.value).getTime()) : '')} />;
  }
  if (field === 'size') return <SizeValue value={value} onChange={onChange} />;
  const choices = field === 'category' ? categories :
    field === 'kind' && op === 'equals' && Object.hasOwn(kinds, value) ? kinds : null;
  if (choices) return <select aria-label="Value" value={value} onChange={e => onChange(e.target.value)}>
    {Object.entries(choices).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
  </select>;
  return <input aria-label="Value" value={value} placeholder={placeholder(rule)} onChange={e => onChange(e.target.value)} />;
}

export function summary(rule: Rule): string {
  const { field, value } = rule;
  const op = displayOp(rule);
  const label = fields[field];
  if (field === 'extension' && op === 'equals' && !value) return 'No extension';
  if (!value) return label + ' · Set a value';
  let display = '“' + value + '”';
  let comparison = operators(rule)[op];
  if (field === 'size') {
    const unit = sizeUnit(value);
    display = (Number(value) / sizeUnits[unit]).toLocaleString(undefined, { maximumFractionDigits: 12 }) + ' ' + unit;
  } else if (op === 'within') {
    display = value.startsWith('1 ') ? value.slice(0, -1) : value;
  } else if (dateFields.includes(field)) {
    const date = new Date(Number(value));
    // The parser stores inclusive range starts as one millisecond before the boundary.
    if (op === 'after' && date.getMilliseconds() === 999) {
      date.setTime(date.getTime() + 1);
      comparison = 'from';
    }
    display = date.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: date.getSeconds() ? 'medium' : 'short' });
  } else if (field === 'kind' && Object.hasOwn(kinds, value)) {
    display = kinds[value].toLowerCase();
  } else if (field === 'category' && Object.hasOwn(categories, value)) {
    display = categories[value].toLowerCase();
  } else if (field === 'extension' && op === 'regex' && value === IMAGE_EXTENSIONS) {
    return 'Image files';
  }
  return [label, comparison, display].join(' ');
}

function SearchOptions({
  hidden, setHidden, packages, setPackages, sensitive, setSensitive, diacritics = true, setDiacritics,
  trash = false, setTrash, folderSizes = false, setFolderSizes, depth, setDepth, limit = 50000, setLimit,
}: Props) {
  const [expanded, setExpanded] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const id = useId();
  useLayoutEffect(() => {
    if (expanded) panel.current?.scrollIntoView?.({ block: 'nearest' });
  }, [expanded]);
  const toggles = [
    { label: 'Hidden items', checked: hidden, change: setHidden },
    { label: 'Package contents', checked: packages, change: setPackages },
    { label: 'Include trash', checked: trash, change: setTrash },
    { label: 'Case sensitive', checked: sensitive, change: setSensitive },
    { label: 'Ignore accents', checked: !diacritics, change: (value: boolean) => setDiacritics(!value) },
    { label: 'Calculate folder sizes', checked: folderSizes, change: setFolderSizes,
      title: 'Sums the sizes of included files inside each folder. This uses Thorough mode and can take longer.' },
  ];
  const details = [
    ...toggles.filter(t => t.checked).map(t => t.label),
    'Depth ' + depth, 'Up to ' + limit.toLocaleString() + (limit === 1 ? ' result' : ' results'),
  ].join(' · ');
  return <div className="search-options" ref={panel}>
    <button type="button" className="options-toggle" aria-label="Search options" aria-expanded={expanded}
      aria-controls={id} title={details} onClick={() => setExpanded(!expanded)}>
      <ChevronDown />Search options
      {!expanded && <span>{details}</span>}
    </button>
    <div id={id} className="options" hidden={!expanded}>
      {toggles.map(({ label, checked, change, title }) => <label key={label} title={title}>
        <input type="checkbox" checked={checked} onChange={e => change(e.target.checked)} />{label}
      </label>)}
      <div className="rule-limits">
        <label title="Set to 1 to search only the selected folders.">Depth
          <PositiveNumber label="Depth" value={depth} max={1000} onChange={setDepth} />
        </label>
        <label>Result limit
          <PositiveNumber label="Result limit" value={limit} max={50000} onChange={setLimit} />
        </label>
      </div>
    </div>
  </div>;
}

export function RuleEditor(props: Props) {
  const { rules, setRules, templates, onSaveFilter, any, setAny, advanced, setAdvanced } = props;
  const editor = useRef<HTMLElement>(null);
  const chips = useRef<HTMLDivElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const [focusedIndex, setFocusedIndex] = useState(0);
  const hintId = useId();
  const focusNext = useRef<{ index: number; control: 'attribute' | 'value' } | null>(null);
  useLayoutEffect(() => {
    if (!focusNext.current) return;
    const { index, control } = focusNext.current;
    if (!advanced) {
      const target = chips.current?.querySelectorAll<HTMLButtonElement>('.rule-chip-edit')[index];
      (target ?? document.querySelector<HTMLInputElement>('.searchbox input'))?.focus();
      focusNext.current = null;
      return;
    }
    const row = editor.current?.querySelectorAll('.rule')[index];
    const target = row?.querySelector<HTMLElement>(control === 'attribute' ? 'select' : '.rule-value input, .rule-value select');
    (target ?? addButton.current)?.focus();
    focusNext.current = null;
  }, [advanced, rules]);

  const change = (index: number, patch: Partial<Rule>) => {
    setRules(list => list.map((rule, i) => i === index ? { ...rule, ...patch } : rule));
  };
  const insertRule = (index: number) => {
    focusNext.current = { index, control: 'attribute' };
    setRules(list => [...list.slice(0, index), scopeRule(props.scope, ''), ...list.slice(index)]);
  };
  const removeRule = (index: number, count = 1) => {
    focusNext.current = { index: Math.min(index, rules.length - count - 1), control: 'attribute' };
    setRules(list => list.filter((_, i) => i < index || i >= index + count));
  };
  const fieldChanged = (index: number, field: string) => {
    const current = rules[index];
    // Changing where to look needn't discard an already entered phrase.
    if ((current.field === 'name' || isContentField(current.field)) && (field === 'name' || isContentField(field))) {
      const allowed = operators({ ...current, field });
      change(index, { field, op: Object.hasOwn(allowed, current.op) ? current.op : 'contains' });
      return;
    }
    if (dateFields.includes(field) && dateFields.includes(rules[index].field)) {
      change(index, { field });
      return;
    }
    const op = dateFields.includes(field) ? 'after' : field === 'size' ? 'greater'
      : ['kind', 'category', 'extension'].includes(field) ? 'equals' : 'contains';
    const value = field === 'category' ? 'image' : field === 'kind' ? 'file' : '';
    change(index, { field, op, value });
  };
  const operatorChanged = (index: number, op: string) => {
    if (op === 'within') change(index, { op, value: '7 days' });
    else if (rules[index].op === 'within') change(index, { op, value: '' });
    else change(index, { op });
  };

  if (!advanced) {
    if (!rules.length) return null;
    return <div className="chips" role="group" aria-label="Search rules" ref={chips}>
      {rules.map((rule, i) => {
        // Show a natural-language interval once. Both exact boundaries remain
        // independently editable in Rules. ANY mode always shows both.
        if (!any && i > 0 && intervalAt(templates, i - 1)) return null;
        const interval = !any && intervalAt(templates, i);
        const label = interval ? fields[rule.field] + ' ' + interval :
          templates[i] === 'week' ? 'Modified in the last 7 days' : summary(rule);
        const detail = interval ? summary(rule) + ' · ' + summary(rules[i + 1]) : summary(rule);
        return <React.Fragment key={i}>
          {i > 0 && <span className="rule-join">{any ? 'or' : 'and'}</span>}
          <div className="rule-chip">
            <button className="rule-chip-edit" type="button" title={'Edit rule · ' + detail} onClick={() => {
              focusNext.current = { index: i, control: 'value' };
              setAdvanced(true);
            }}>{label}</button>
            <button type="button" aria-label={'Remove rule ' + label} title="Remove rule"
              onClick={() => removeRule(i, interval ? 2 : 1)}><X /></button>
          </div>
        </React.Fragment>;
      })}
    </div>;
  }

  const activeIndex = Math.min(focusedIndex, rules.length - 1);
  const active = rules[activeIndex];
  function setMidnight(daysAgo: number) {
    const date = new Date();
    date.setDate(date.getDate() - daysAgo);
    date.setHours(0, 0, 0, 0);
    focusNext.current = { index: activeIndex, control: 'value' };
    change(activeIndex, { value: String(date.getTime()) });
  }

  return (
    <section className="rules" aria-label="Edit search rules" ref={editor}>
      <div className="toolbar rules-heading">
        <label>Match
          <select aria-label="Match rules" value={any ? 'any' : 'all'} onChange={e => setAny(e.target.value === 'any')}>
            <option value="all">all rules</option>
            <option value="any">any rule</option>
          </select>
        </label>
        <span className="spacer" />
        <button type="button" disabled={!rules.length} onClick={onSaveFilter} aria-haspopup="dialog"
          title="Reuse these rules in any folder"><ListFilterPlus />Save as filter</button>
        <button type="button" ref={addButton} onClick={() => insertRule(rules.length)}><Plus />Add rule</button>
      </div>

      {rules.map((rule, i) => {
        const choices = operators(rule);
        const fixedDate = dateFields.includes(rule.field) && rule.op !== 'within';
        return <div className={fixedDate ? 'rule fixed-date' : 'rule'} key={i} role="group" aria-label={'Rule ' + (i + 1)}
          aria-describedby={activeIndex === i ? hintId : undefined} onFocus={() => setFocusedIndex(i)}>
          <select aria-label="Attribute" value={rule.field} onChange={e => fieldChanged(i, e.target.value)}>
            {Object.entries(fields).map(([field, label]) => <option key={field} value={field}>{label}</option>)}
          </select>
          <select aria-label="Operator" value={displayOp(rule)} onChange={e => operatorChanged(i, e.target.value)}>
            {Object.entries(choices).map(([op, label]) => <option key={op} value={op}>{label}</option>)}
          </select>
          <div className="rule-value">
            <RuleValue rule={rule} onChange={value => change(i, { value })} />
          </div>
          <div className="rule-actions">
            <button type="button" aria-label={'Insert rule after rule ' + (i + 1)}
              title="Insert rule below" onClick={() => insertRule(i + 1)}><Plus /></button>
            <button type="button" aria-label="Remove rule" title="Remove rule" onClick={() => removeRule(i)}><X /></button>
          </div>
        </div>;
      })}
      <div className="rule-guide">
        <Info aria-hidden="true" />
        <span id={hintId} aria-live="polite">{active ? guidance(active) : 'Add a rule to match names, sizes, dates and more.'}</span>
        {active && dateFields.includes(active.field) && active.op !== 'within' &&
          <div className="date-shortcuts">
            <button type="button" title="Set to midnight today" onClick={() => setMidnight(0)}>Today</button>
            <button type="button" title="Set to midnight yesterday" onClick={() => setMidnight(1)}>Yesterday</button>
          </div>}
      </div>
      <SearchOptions {...props} />
    </section>
  );
}

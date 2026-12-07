import React from 'react';
import { Plus, X } from 'lucide-react';

type Rule = { field: string; op: string; value: string };
type Props = {
  rules: Rule[];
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
  depth: number;
  setDepth: (v: number) => void;
};

const dateFields = ['modified', 'created', 'accessed'];
const stringOps = ['contains', 'not_contains', 'equals', 'starts', 'ends', 'glob', 'regex'];
const numericOps = ['equals', 'greater', 'less', 'after', 'before'];

function formatDateForInput(epochMs: number): string {
  const d = new Date(epochMs);
  if (!Number.isFinite(d.getTime())) return '';
  return new Date(epochMs - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}

export function RuleEditor({
  rules, setRules, any, setAny, advanced, setAdvanced,
  hidden, setHidden, packages, setPackages, sensitive, setSensitive, depth, setDepth,
}: Props) {
  const update = (i: number, key: keyof Rule, value: string) => {
    setRules(r => r.map((v, j) => j === i ? { ...v, [key]: value } : v));
  };

  const addRule = () => {
    setRules(r => [...r, { field: 'name', op: 'contains', value: '' }]);
  };

  const removeRule = (i: number) => {
    setRules(r => r.filter((_, j) => i !== j));
  };

  const fieldChanged = (i: number, field: string) => {
    setRules(r => r.map((v, j) => j === i ? {
      field,
      op: dateFields.includes(field) || field === 'size' ? 'greater' : 'contains',
      value: '',
    } : v));
  };

  if (!advanced) {
    return (
      <div className="chips">
        {rules.map((r, i) => (
          <button key={i} onClick={() => setAdvanced(true)}>
            {r.field} {r.op.replace('_', ' ')}{' '}
            {dateFields.includes(r.field) ? (r.value ? new Date(Number(r.value)).toLocaleString() : '') : r.value}
          </button>
        ))}
      </div>
    );
  }

  return (
    <section className="rules">
      <div className="toolbar">
        Match
        <select value={any ? 'any' : 'all'} onChange={e => setAny(e.target.value === 'any')}>
          <option value="all">all</option>
          <option value="any">any</option>
        </select>
        rules
        <button onClick={addRule}><Plus /> Add rule</button>
      </div>

      {rules.map((r, i) => (
        <div className="rule" key={i}>
          <select aria-label="Attribute" value={r.field} onChange={e => fieldChanged(i, e.target.value)}>
            {['name', 'extension', 'path', 'kind', 'size', ...dateFields].map(f => (
              <option key={f}>{f}</option>
            ))}
          </select>

          <select aria-label="Operator" value={r.op} onChange={e => update(i, 'op', e.target.value)}>
            {([...dateFields].includes(r.field) || r.field === 'size' ? numericOps : stringOps).map(o => (
              <option key={o} value={o}>{o.replace('_', ' ')}</option>
            ))}
          </select>

          {[...dateFields].includes(r.field) ? (
            <input aria-label="Date" type="datetime-local" value={r.value ? formatDateForInput(Number(r.value)) : ''} onChange={e => update(i, 'value', e.target.value ? String(new Date(e.target.value).getTime()) : '')} />
          ) : (
            <input aria-label="Value" placeholder={r.field === 'size' ? 'Bytes' : r.field === 'kind' ? 'file, folder, symlink' : 'Value'} value={r.value} onChange={e => update(i, 'value', e.target.value)} />
          )}

          <button aria-label="Remove rule" onClick={() => removeRule(i)}><X /></button>
        </div>
      ))}

      <div className="toolbar options">
        <label><input type="checkbox" checked={hidden} onChange={e => setHidden(e.target.checked)} /> Hidden items</label>
        <label><input type="checkbox" checked={packages} onChange={e => setPackages(e.target.checked)} /> Package contents</label>
        <label><input type="checkbox" checked={sensitive} onChange={e => setSensitive(e.target.checked)} /> Case sensitive</label>
        <label>Depth <input type="number" min="1" max="1000" value={depth} onChange={e => setDepth(Number(e.target.value) || 100)} /></label>
      </div>
    </section>
  );
}

import React, { useState } from 'react';
import { ListFilter, X } from 'lucide-react';
import { CustomFilter, intervalAt, isBound, nameKey, resolveRule } from '../filterRules';
import { SearchDialog } from './SearchTools';
import { SidebarGroup } from './FolderLocations';
import { summary } from './RuleEditor';

type Criteria = Omit<CustomFilter, 'name'>;
export type FilterDialogState = { type: 'save' } | { type: 'apply' | 'delete'; filter: CustomFilter };

function describe(filter: Criteria) {
  const now = new Date();
  const descriptions: string[] = [];
  const { rules, any } = filter;
  for (let i = 0; i < rules.length; i++) {
    const rule = rules[i];
    const interval = !any && intervalAt(rules, i);
    if (interval && isBound(rule)) {
      descriptions.push((rule.field === 'created' ? 'Created ' : 'Modified ') + interval);
      i++;
    } else if (rule === 'week') {
      descriptions.push('Modified in the last 7 days');
    } else {
      descriptions.push(summary(resolveRule(rule, now)));
    }
  }
  return descriptions;
}

function settings(filter: Criteria) {
  return [filter.any ? 'Match any' : 'Match all', filter.sensitive && 'Case sensitive',
    !filter.diacritics && 'Ignore accents', filter.trash && 'Include trash', filter.folderSizes && 'Folder sizes',
    filter.limit !== 50_000 && 'Limit ' + filter.limit.toLocaleString(),
    filter.hidden && 'Hidden items', filter.packages && 'Package contents', 'Depth ' + filter.depth]
    .filter(Boolean).join(' · ');
}

function Preview({ filter }: { filter: Criteria }) {
  return <div className="filter-preview">
    <b>{settings(filter)}</b>
    <ul>{describe(filter).map((rule, i) => <li key={i}>{rule}</li>)}</ul>
  </div>;
}

export function CustomFilters({ filters, onApply, onRemove }: {
  filters: CustomFilter[]; onApply: (filter: CustomFilter) => void; onRemove: (filter: CustomFilter) => void;
}) {
  if (!filters.length) return null;
  return <SidebarGroup name="Custom filters">
    {filters.map(filter => <div className="location shortcut" key={filter.name}>
      <button title={[filter.name, settings(filter), ...describe(filter)].join('\n')} onClick={() => onApply(filter)}>
        <ListFilter /><span>{filter.name}</span>
      </button>
      <button className="icon-only hover-action" aria-label={'Remove filter ' + filter.name}
        title="Remove custom filter" onClick={() => onRemove(filter)}><X /></button>
    </div>)}
  </SidebarGroup>;
}

export function FilterDialog({ state, current, filters, onSave, onClose, onApply, onDelete }: {
  state: FilterDialogState; current: Criteria; filters: CustomFilter[];
  onSave: (name: string) => void; onClose: () => void;
  onApply: (filter: CustomFilter, add: boolean) => void; onDelete: (filter: CustomFilter) => void;
}) {
  const [name, setName] = useState('');
  const cancel = <button type="button" onClick={onClose}>Cancel</button>;

  if (state.type === 'save') {
    const duplicate = filters.find(item => nameKey(item.name) === nameKey(name));
    return <SearchDialog title="Save as filter" onClose={onClose}>
      <form onSubmit={event => {
        event.preventDefault();
        if (name.trim() && !duplicate) onSave(name.trim());
      }}>
        <label>Filter name<input value={name} required maxLength={100} placeholder="e.g. Large PDFs"
          onChange={event => setName(event.target.value)} /></label>
        <p>Reuse these rules and options in any folder.</p>
        <Preview filter={current} />
        {duplicate && <p role="alert">A filter named “{duplicate.name}” already exists. Replace it or choose another name.</p>}
        <div className="dialog-actions">
          {cancel}
          {duplicate
            ? <button className="primary" type="button" onClick={() => onSave(name.trim())}>Replace filter</button>
            : <button className="primary" type="submit" disabled={!name.trim()}>Save</button>}
        </div>
      </form>
    </SearchDialog>;
  }

  const { filter } = state;
  if (state.type === 'delete') {
    return <SearchDialog title="Delete custom filter?" onClose={onClose}>
      <p>Remove “{filter.name}” from your custom filters? Your current search will stay as it is.</p>
      <div className="dialog-actions">
        {cancel}
        <button className="stop" onClick={() => onDelete(filter)}>Delete filter</button>
      </div>
    </SearchDialog>;
  }

  return <SearchDialog title={'Apply “' + filter.name + '”'} onClose={onClose}>
    <p>Keep your current rules and add this filter, or replace the current rules and search text.</p>
    <Preview filter={filter} />
    <p>The filter’s options will apply to all rules. Your folders will stay the same.</p>
    <div className="dialog-actions">
      {cancel}
      <button className="secondary" onClick={() => onApply(filter, false)}>Replace rules</button>
      <button className="primary" onClick={() => onApply(filter, true)}>Add to rules</button>
    </div>
  </SearchDialog>;
}

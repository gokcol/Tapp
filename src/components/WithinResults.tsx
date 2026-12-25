import React, { useState } from 'react';
import { expressionHelp, scopeRule, searchScopes, type SearchScope } from '../filterRules';
import { SearchDialog, type Rule } from './SearchTools';

export function WithinResults({ count, local, onClose, onSearch }: {
  count: number; local: boolean; onClose: () => void; onSearch: (rule: Rule) => void;
}) {
  const [scope, setScope] = useState<SearchScope>('content');
  const [text, setText] = useState('');
  return <SearchDialog title="Search within results" className="within-dialog" onClose={onClose}>
    <form onSubmit={e => {
      e.preventDefault();
      if (text.trim()) onSearch(scopeRule(scope, text));
    }}>
      <p>Search only the {count.toLocaleString()} visible {count === 1 ? 'item' : 'items'}. {local
        ? 'Uses the local snapshot.' : 'Folders are not searched recursively.'}</p>
      <label>Look in
        <select aria-label="Refinement scope" value={scope} onChange={e => setScope(e.target.value as SearchScope)}>
          {Object.entries(searchScopes).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
        </select>
      </label>
      <label>Find
        <input data-dialog-focus required aria-label="Refinement query" value={text} spellCheck={false}
          placeholder={scope === 'expression' ? 'receipt NEAR/10 travel' : scope === 'smart' ? 'Invoices from the last year' : scope === 'meaning' ? 'Describe a topic' : 'Enter text'}
          onChange={e => setText(e.target.value)} />
      </label>
      {scope === 'expression' && <p>{expressionHelp}</p>}
      <div className="dialog-actions">
        <button type="button" onClick={onClose}>Cancel</button>
        <button type="submit" disabled={!text.trim()} className="primary">Search results</button>
      </div>
    </form>
  </SearchDialog>;
}

import React from 'react';
import {
  ListFilterPlus, Database, ChevronDown, CornerDownLeft, Eraser, FilePlus2, Languages, Layers,
  Plus, Search, SlidersHorizontal, Square, X,
} from 'lucide-react';
import { presets } from './SearchTools';
import { contentFormats, expressionHelp, type CustomFilter, type SearchScope, searchScopes } from '../filterRules';

type Props = {
  text: string;
  setText: (value: string, composing?: boolean) => void;
  scope: SearchScope;
  setScope: (value: SearchScope) => void;
  contentSearch: boolean;
  mode: string;
  setMode: (mode: string) => void;
  language: string;
  setLanguage: (language: string) => void;
  ready: boolean;
  busy: boolean;
  onStart: () => void;
  onFocusResults: React.KeyboardEventHandler<HTMLInputElement>;
  onStop: () => void;
  workspace: React.ReactNode;
  folderSizes: boolean;
  inputRef: React.RefObject<HTMLInputElement | null>;
  languages: Record<string, { name: string }>;
  onImportPack: React.ChangeEventHandler<HTMLInputElement>;
  advanced: boolean;
  ruleCount: number;
  onToggleRules: () => void;
  onPreset: (id: string) => void;
  filters: CustomFilter[];
  onApplyFilter: (filter: CustomFilter) => void;
  onSaveFilter: () => void;
  onClear: () => void;
  hasCriteria: boolean;
  onDocuments: () => void;
  indexed: boolean;
  canUseLocal: boolean;
  cacheActive: boolean;
  ocr: boolean;
  children: React.ReactNode;
};

const modes = [
  ['hybrid', 'Hybrid', 'Index and scan'],
  ['local', 'Local', 'Local index only'],
  ['fast', 'Fast', 'System index only'],
  ['thorough', 'Thorough', 'Scan folders'],
];

const examples: Record<string, string> = {
  en: 'PDFs modified last month',
  de: 'PDF-Dateien letzten Monat geändert',
  fr: 'PDF modifiés le mois dernier',
  es: 'PDF modificados el mes pasado',
  tr: 'Geçen ay değiştirilen PDF dosyaları',
};

const scopeHelp: Record<SearchScope, string> = {
  name: 'Search filenames or describe the files you want in the selected language.',
  expression: expressionHelp,
  smart: 'Combine multilingual keywords with meaning. Add a file type, size or time period to narrow the search.',
  meaning: 'Find related passages with the optional offline multilingual model.',
  content: 'Find the exact phrase in ' + contentFormats + ' files.',
  name_or_content: 'Check the filename first, then look for the phrase in ' + contentFormats + ' files.',
};

export function SearchBar({
  text, setText, scope, setScope, contentSearch, mode, setMode, language, setLanguage, ready, busy, onStart, onStop, onFocusResults,
  workspace, inputRef, languages, onImportPack, advanced, ruleCount,
  onToggleRules, children, onPreset, onClear, hasCriteria, onDocuments, indexed, canUseLocal, cacheActive, ocr,
  filters, onApplyFilter, onSaveFilter, folderSizes,
}: Props) {
  const currentMode = modes.find(([key]) => key === mode)!;
  const scopeDescription = React.useId();
  const modeHelp = mode === 'local' ? 'Use a local snapshot built in Index & OCR. Choose Hybrid for unindexed files.' : contentSearch && folderSizes ? 'Folder totals require Thorough mode.'
    : contentSearch ? 'Hybrid prioritizes system index hits during a full content scan. Thorough skips the system index.'
    : folderSizes ? 'Turn off Calculate folder sizes in Search options to change mode.' : currentMode[2];
  const modeTitle = 'Search mode · ' + currentMode[1] + ' · ' + modeHelp;
  const languageTitle = 'Search language · ' + languages[language].name;
  const rulesTitle = 'Rules (' + ruleCount + ')';
  const placeholder = scope === 'smart' ? 'Try “PDFs about travel expenses from the last 2 years”' : scope === 'expression' ? '(invoice OR receipt) AND NOT draft' : scope === 'meaning' ? 'Describe a topic or idea…' : scope !== 'name' ? 'Enter a phrase…' : ruleCount ? 'Add a filename or search phrase…' :
    examples[language] ? 'Filename or “' + examples[language] + '”' : 'Filename or search phrase…';

  return <header className="search-header">
    {workspace}
    <div className="searchbox">
      <label className="choice query-scope" title={scopeHelp[scope]}>
        <Search /><span>{searchScopes[scope]}</span><ChevronDown />
        <select aria-label="Search scope" aria-describedby={scopeDescription} value={scope}
          onChange={e => setScope(e.target.value as SearchScope)}>
          {Object.entries(searchScopes).map(([value, name]) => <option key={value} value={value}>{name}</option>)}
        </select>
      </label>
      <span hidden id={scopeDescription}>{scopeHelp[scope]}</span>
      <input ref={inputRef} autoFocus value={text} spellCheck={false} autoComplete="off"
        onChange={e => setText(e.target.value, (e.nativeEvent as InputEvent).isComposing)}
        onCompositionEnd={e => setText(e.currentTarget.value)}
        onKeyDown={e => {
          if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); onStart(); }
          else onFocusResults(e);
        }}
        aria-label="Search query" aria-describedby={scopeDescription} placeholder={placeholder}
      />
      {text && <button className="icon-only" aria-label="Clear query" title="Clear query"
        onClick={() => { setText(''); inputRef.current?.focus(); }}><X /></button>}
      {busy
        ? <button className="stop" onClick={onStop} title="Stop search (Esc)"><Square />Stop</button>
        : <button className="primary" disabled={!ready} onClick={onStart} title="Search (Enter)">Search<CornerDownLeft /></button>}
    </div>

    {scope === 'expression' && !advanced && <div className="expression-hint">
      Combine terms with <span>AND, OR, NOT</span> or search nearby words with <span>budget NEAR/10 tax</span>. Quote exact phrases.
    </div>}
    <div className="search-tools">
      <label className="choice quick-add" title="Add quick filter">
        <Plus /><span className="toolbar-label">Add filter</span><ChevronDown />
        <select aria-label="Add quick filter" value="" onChange={event => {
          const id = event.target.value;
          if (id === 'save') onSaveFilter();
          else if (id.startsWith('custom:')) onApplyFilter(filters[Number(id.slice(7))]);
          else onPreset(id);
        }}>
          <option value="" disabled>Choose a filter</option>
          {!!filters.length && <optgroup label="Custom filters">
            {filters.map((item, index) => <option key={item.name} value={'custom:' + index}>{item.name}</option>)}
          </optgroup>}
          <optgroup label="Quick filters">
            {presets.map(preset => <option key={preset.id} value={preset.id}>{preset.name}{preset.hint ? ' · ' + preset.hint : ''}</option>)}
          </optgroup>
          {!!ruleCount && <option value="save">Save current rules as filter…</option>}
        </select>
      </label>
      <button className="rules-toggle" aria-expanded={advanced} onClick={onToggleRules} aria-label={rulesTitle} title={rulesTitle}>
        <SlidersHorizontal /><span>
          <span className="toolbar-label">Rules (</span><span className="toolbar-count">{ruleCount}</span><span className="toolbar-label">)</span>
        </span>
      </button>
      {!advanced && ruleCount > 0 && <button className="quick-save" aria-label="Save as filter" aria-haspopup="dialog"
        title="Reuse these rules in any folder" onClick={onSaveFilter}>
        <ListFilterPlus /><span className="toolbar-label">Save as filter</span>
      </button>}
      {hasCriteria && <button className="clear-all" onClick={onClear} aria-label="Clear all" title="Clear all search criteria">
        <Eraser /><span className="toolbar-label">Clear all</span>
      </button>}
      <div className="search-preferences">
        <label className="choice mode" title={modeTitle}>
          <Layers /><span className="toolbar-label">{currentMode[1]}</span><ChevronDown />
          <select aria-label="Search mode" disabled={folderSizes} value={mode} onChange={e => setMode(e.target.value)}>
            {modes.map(([key, title, detail]) => <option key={key} value={key} disabled={(contentSearch && key === 'fast') || (key === 'local' && !canUseLocal)}>{title} · {detail}</option>)}
          </select>
        </label>
        <button className="document-options" data-active={indexed || cacheActive || ocr}
          onClick={onDocuments} aria-haspopup="dialog" disabled={busy} aria-label="Index and OCR settings"
          title={'Local index ' + (indexed ? 'on' : 'off') + ' · Document cache ' + (cacheActive ? 'enabled' : 'off here') + ' · OCR ' + (ocr ? 'on' : 'off')}>
          <Database /><span className="toolbar-label">{indexed && ocr ? 'Index + OCR' : indexed ? 'Index on' : ocr ? 'OCR on' : cacheActive ? 'Cache on' : 'Index & OCR'}</span>
        </button>
        <label className="choice language" title={languageTitle}>
          <Languages /><span className="toolbar-label">{languages[language].name}</span><ChevronDown />
          <select aria-label="Search language" value={language} onChange={e => setLanguage(e.target.value)}>
            {Object.entries(languages).map(([code, pack]) => <option key={code} value={code}>{pack.name}</option>)}
          </select>
        </label>
        <label className="choice import-language" title="Import language pack (.json)">
          <FilePlus2 />
          <input type="file" aria-label="Import language pack" accept=".json" onChange={onImportPack} />
        </label>
      </div>
    </div>
    <div className="criteria" onKeyDown={e => {
      if (e.key === 'Enter' && e.target instanceof HTMLInputElement && !e.nativeEvent.isComposing) {
        e.preventDefault();
        onStart();
      }
    }}>{children}</div>
  </header>;
}

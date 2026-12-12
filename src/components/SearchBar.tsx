import React from 'react';
import {
  BookmarkPlus, Database, ChevronDown, CornerDownLeft, Eraser, FilePlus2, Languages, Layers,
  PanelLeft, Plus, Search, Settings, SlidersHorizontal, Square, X,
} from 'lucide-react';
import { presets } from './SearchTools';
import { LocationPicker } from './LocationPicker';
import { contentFormats, type CustomFilter, type SearchScope, searchScopes } from '../filterRules';

type Props = {
  text: string;
  setText: (value: string) => void;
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
  onChooseLocation: () => void;
  roots: string[];
  favorites: string[];
  recent: string[];
  onSelect: (paths: string[]) => void;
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
  onSave: () => void;
  onAppearance: () => void;
  onDocuments: () => void;
  indexed: boolean;
  ocr: boolean;
  sidebar: boolean;
  onToggleSidebar: () => void;
  children: React.ReactNode;
};

const modes = [
  ['hybrid', 'Hybrid', 'Index and scan'],
  ['fast', 'Fast', 'Index only'],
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
  meaning: 'Find related passages with the optional offline multilingual model.',
  content: 'Find the exact phrase in ' + contentFormats + ' files.',
  name_or_content: 'Check the filename first, then look for the phrase in ' + contentFormats + ' files.',
};

export function SearchBar({
  text, setText, scope, setScope, contentSearch, mode, setMode, language, setLanguage, ready, busy, onStart, onStop, onFocusResults,
  onChooseLocation, roots, inputRef, languages, onImportPack, advanced, ruleCount,
  onToggleRules, children, onPreset, onClear, hasCriteria, onSave, onAppearance, onDocuments, indexed, ocr, sidebar, onToggleSidebar,
  filters, onApplyFilter, onSaveFilter, favorites, recent, onSelect, folderSizes,
}: Props) {
  const currentMode = modes.find(([key]) => key === mode)!;
  const scopeDescription = React.useId();
  const modeHelp = contentSearch && folderSizes ? 'Folder totals require Thorough mode.'
    : contentSearch ? 'Hybrid prioritizes system index hits during a full content scan. Thorough skips the system index.'
    : folderSizes ? 'Turn off Calculate folder sizes in Search options to change mode.' : currentMode[2];
  const modeTitle = 'Search mode · ' + currentMode[1] + ' · ' + modeHelp;
  const languageTitle = 'Search language · ' + languages[language].name;
  const rulesTitle = 'Rules (' + ruleCount + ')';
  const mac = /Mac/.test(navigator.platform);
  const placeholder = scope === 'meaning' ? 'Describe a topic or idea…' : scope !== 'name' ? 'Enter a phrase…' : ruleCount ? 'Add a filename or search phrase…' :
    examples[language] ? 'Filename or “' + examples[language] + '”' : 'Filename or search phrase…';

  return <header className="search-header">
    <div className="workspace-bar">
      <button className="icon-only" title={sidebar ? 'Hide sidebar' : 'Show sidebar'} aria-label="Toggle sidebar"
        aria-expanded={sidebar} aria-controls="sidebar" onClick={onToggleSidebar}><PanelLeft /></button>
      <span className="scope-label">Search in</span>
      <LocationPicker roots={roots} onChoose={onChooseLocation} onSelect={onSelect} recent={recent} favorites={favorites} />
      {(contentSearch || indexed) && <button className="document-options" data-active={indexed || ocr}
        onClick={onDocuments} aria-haspopup="dialog" disabled={busy} aria-label="Index and OCR settings"
        title={'Local index ' + (indexed ? 'on' : 'off') + ' · OCR ' + (ocr ? 'on' : 'off')}>
        <Database /><span className="toolbar-label">{indexed && ocr ? 'Index + OCR' : indexed ? 'Index on' : ocr ? 'OCR on' : 'Index & OCR'}</span>
      </button>}
      <button className="save-search" onClick={onSave} disabled={!roots.length} title="Save search" aria-label="Save search">
        <BookmarkPlus /><span className="toolbar-label">Save search</span>
      </button>
      <button className="icon-only appearance-settings" onClick={onAppearance} aria-label="Appearance settings"
        aria-haspopup="dialog" aria-keyshortcuts={mac ? 'Meta+,' : 'Control+,'}
        title={mac ? 'Appearance settings (Cmd+,)' : 'Appearance settings (Ctrl+,)'}><Settings /></button>
    </div>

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
        onChange={e => setText(e.target.value)}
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
      {hasCriteria && <button className="clear-all" onClick={onClear} aria-label="Clear all" title="Clear all search criteria">
        <Eraser /><span className="toolbar-label">Clear all</span>
      </button>}
      <div className="search-preferences">
        <label className="choice mode" title={modeTitle}>
          <Layers /><span className="toolbar-label">{currentMode[1]}</span><ChevronDown />
          <select aria-label="Search mode" disabled={folderSizes} value={mode} onChange={e => setMode(e.target.value)}>
            {modes.map(([key, title, detail]) => <option key={key} value={key} disabled={contentSearch && key === 'fast'}>{title} · {detail}</option>)}
          </select>
        </label>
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

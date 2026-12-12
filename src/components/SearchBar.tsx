import React from 'react';
import {
  BookmarkPlus, ChevronDown, CornerDownLeft, FilePlus2, Languages, Layers,
  PanelLeft, Plus, Search, SlidersHorizontal, Square, X,
} from 'lucide-react';
import { presets } from './SearchTools';
import { LocationPicker } from './LocationPicker';
import type { CustomFilter } from '../filterRules';

type Props = {
  text: string;
  setText: (value: string) => void;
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

export function SearchBar({
  text, setText, mode, setMode, language, setLanguage, ready, busy, onStart, onStop, onFocusResults,
  onChooseLocation, roots, inputRef, languages, onImportPack, advanced, ruleCount,
  onToggleRules, children, onPreset, onClear, hasCriteria, onSave, sidebar, onToggleSidebar,
  filters, onApplyFilter, onSaveFilter, favorites, recent, onSelect, folderSizes,
}: Props) {
  const currentMode = modes.find(([key]) => key === mode)!;
  const placeholder = examples[language] ? 'Filename or “' + examples[language] + '”' : 'Filename or search phrase…';

  return <header className="search-header">
    <div className="workspace-bar">
      <button className="icon-only" title={sidebar ? 'Hide sidebar' : 'Show sidebar'} aria-label="Toggle sidebar"
        aria-expanded={sidebar} aria-controls="sidebar" onClick={onToggleSidebar}><PanelLeft /></button>
      <span className="scope-label">Search in</span>
      <LocationPicker roots={roots} onChoose={onChooseLocation} onSelect={onSelect} recent={recent} favorites={favorites} />
      <button className="save-search" onClick={onSave} disabled={!roots.length}><BookmarkPlus />Save search</button>
    </div>

    <div className="searchbox">
      <Search />
      <input ref={inputRef} autoFocus value={text} spellCheck={false} autoComplete="off"
        onChange={e => setText(e.target.value)}
        onKeyDown={e => {
          if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); onStart(); }
          else onFocusResults(e);
        }}
        aria-label="Search query" placeholder={ruleCount ? 'Add a filename or search phrase…' : placeholder}
      />
      {text && <button className="icon-only" aria-label="Clear query" title="Clear query"
        onClick={() => { setText(''); inputRef.current?.focus(); }}><X /></button>}
      {busy
        ? <button className="stop" onClick={onStop} title="Stop search (Esc)"><Square />Stop</button>
        : <button className="primary" disabled={!ready} onClick={onStart} title="Search (Enter)">Search<CornerDownLeft /></button>}
    </div>

    <div className="search-tools">
      <label className="choice quick-add"><Plus />Add filter<ChevronDown />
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
      <button className="rules-toggle" aria-expanded={advanced} onClick={onToggleRules}>
        <SlidersHorizontal />Rules ({ruleCount})
      </button>
      {hasCriteria && <button className="clear-all" onClick={onClear}>Clear all</button>}
      <span className="spacer" />
      <label className="choice mode" title={folderSizes ? 'Folder totals require a thorough scan. Turn them off in Search options to change mode.' : currentMode[2]}>
        <Layers />{currentMode[1]}<ChevronDown />
        <select aria-label="Search mode" disabled={folderSizes} value={mode} onChange={e => setMode(e.target.value)}>
          {modes.map(([key, title, detail]) => <option key={key} value={key}>{title} · {detail}</option>)}
        </select>
      </label>
      <label className="choice language" title="Search language">
        <Languages /><span>{languages[language].name}</span><ChevronDown />
        <select aria-label="Search language" value={language} onChange={e => setLanguage(e.target.value)}>
          {Object.entries(languages).map(([code, pack]) => <option key={code} value={code}>{pack.name}</option>)}
        </select>
      </label>
      <label className="choice import-language" title="Import language pack (.json)">
        <FilePlus2 />
        <input type="file" aria-label="Import language pack" accept=".json" onChange={onImportPack} />
      </label>
    </div>
    <div className="criteria" onKeyDown={e => {
      if (e.key === 'Enter' && e.target instanceof HTMLInputElement && !e.nativeEvent.isComposing) {
        e.preventDefault();
        onStart();
      }
    }}>{children}</div>
  </header>;
}

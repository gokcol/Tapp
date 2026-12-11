import React from 'react';
import { Search, FolderOpen, Languages, SlidersHorizontal, Square } from 'lucide-react';

type Props = {
  text: string;
  setText: (v: string) => void;
  mode: string;
  setMode: (v: string) => void;
  language: string;
  setLanguage: (v: string) => void;
  ready: boolean;
  busy: boolean;
  onInterpret: () => void;
  onStart: () => void;
  onStop: () => void;
  onChooseLocation: () => void;
  rootsCount: number;
  notice?: string;
  inputRef: React.Ref<HTMLInputElement>;
  languages: Record<string, { name: string }>;
  onImportPack: React.ChangeEventHandler<HTMLInputElement>;
  advanced: boolean;
  ruleCount: number;
  onToggleRules: () => void;
  children?: React.ReactNode;
};

export function SearchBar({
  text, setText, mode, setMode, language, setLanguage,
  ready, busy, onInterpret, onStart, onStop,
  onChooseLocation, rootsCount, notice,
  inputRef, languages, onImportPack, advanced, ruleCount, onToggleRules, children,
}: Props) {
  return (
    <header>
      <h1>Find your files.</h1>
      <p>Describe what you're looking for. Fine-tune anything.</p>

      <div className="searchbox">
        <Search />
        <input
          ref={inputRef}
          value={text}
          onChange={e => { setText(e.target.value); }}
          onKeyDown={e => { if (e.key === 'Enter') onInterpret(); }}
          aria-label="Search query" placeholder='PDF files modified last month, or a filename'
        />
        <button onClick={onInterpret}>Interpret</button>
        <button className="primary" disabled={!ready || busy} onClick={onStart}>Search</button>
        {busy && <button onClick={onStop}><Square /> Stop</button>}
      </div>

      <div className="toolbar">
        <button onClick={onChooseLocation}>
          <FolderOpen /> {rootsCount} location{rootsCount === 1 ? '' : 's'}
        </button>

        <select aria-label="Search mode" value={mode} onChange={e => setMode(e.target.value)}>
          <option value="hybrid">Hybrid · index + scan</option>
          <option value="fast">Fast · index only</option>
          <option value="thorough">Thorough · scan</option>
        </select>

        <Languages />
        <select aria-label="Search language" value={language} onChange={e => setLanguage(e.target.value)}>
          {Object.entries(languages).map(([code, pack]) => (
            <option key={code} value={code}>{pack.name}</option>
          ))}
        </select>

        <label className="import">+ Language<input type="file" accept=".json" onChange={onImportPack} /></label>
        <button aria-expanded={advanced} onClick={onToggleRules}><SlidersHorizontal />Rules ({ruleCount})</button>
      </div>

      {notice && <div className="notice">{notice}</div>}
      {children}
    </header>
  );
}

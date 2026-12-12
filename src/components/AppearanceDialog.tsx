import React from 'react';
import {
  Armchair, Check, FileSpreadsheet, FileText, Folder, Monitor, Moon, PanelsTopLeft,
  RotateCcw, Rows3, Search, SlidersHorizontal, Sun,
} from 'lucide-react';
import { Appearance, choices, defaults, looks, selectedLook } from '../appearance';
import { SearchDialog } from './SearchTools';

const presetIcons = { Classic: PanelsTopLeft, Minimal: Rows3, Comfortable: Armchair };
const themeIcons = { system: Monitor, light: Sun, dark: Moon };
const sampleFiles = [
  ['Annual report.pdf', 'Finance / 2026', '2.4 MB'],
  ['Budget report.xlsx', 'Finance', '864 KB'],
  ['Field report.pdf', 'Research', '1.2 MB'],
  ['Weekly report.docx', 'Projects', '92 KB'],
];

function Preview({ toolbar, density }: Appearance) {
  const labels = toolbar === 'labels';
  return <div className="look-preview" aria-hidden="true">
    <div className="sample-query"><Search /><span>report</span><span className="sample-action">Search</span></div>
    <div className="sample-tools">
      <Folder />{labels && 'Documents'}<SlidersHorizontal />{labels && 'Rules'}
    </div>
    <div className="sample-columns"><span>Name</span>Size</div>
    {sampleFiles.map(([file, path, size]) => (
      <div className="sample-row" key={file}>
        {file.endsWith('xlsx') ? <FileSpreadsheet /> : <FileText />}
        <span>{file}{density === 'comfortable' && <small>{path}</small>}</span>
        <small>{size}</small>
      </div>
    ))}
  </div>;
}

export function AppearanceDialog({ value, sidebar, onChange, onApply, onClose }: {
  value: Appearance;
  sidebar: boolean;
  onChange: (next: Appearance, sidebar?: boolean) => void;
  onApply: () => void;
  onClose: () => void;
}) {
  const preset = selectedLook(value);
  function segments(key: 'theme' | 'buttons' | 'accent', label: string) {
    return <div className="look-field">
      <div>{label}{key === 'accent' && <small>{choices.accent[value.accent]}</small>}</div>
      <div role="group" aria-label={label} className={key === 'accent' ? 'swatches' : 'segments'}>
        {Object.entries(choices[key]).map(([id, name]) => {
          const Icon = key === 'theme' ? themeIcons[id as keyof typeof themeIcons] : null;
          return <button key={id} aria-pressed={value[key] === id} aria-label={name} title={name}
            data-accent={key === 'accent' ? id : undefined}
            onClick={() => onChange({ ...value, [key]: id })}>
            {key === 'accent' ? value.accent === id && <Check /> : <>{Icon && <Icon />}{name}</>}
          </button>;
        })}
      </div>
    </div>;
  }
  function select(key: 'toolbar' | 'text' | 'density' | 'corners' | 'dividers', label: string) {
    return <label className="look-select">{label}
      <select value={value[key]} aria-label={label}
        onChange={e => onChange({ ...value, [key]: e.currentTarget.value })}>
        {Object.entries(choices[key]).map(([id, name]) => <option value={id} key={id}>{name}</option>)}
      </select>
    </label>;
  }
  return <SearchDialog title="Appearance" onClose={onClose} className="appearance-dialog">
    <div className="look-content">
      <div className="look-presets" role="group" aria-label="Presets">
        {(Object.keys(looks) as (keyof typeof looks)[]).map(name => {
          const Icon = presetIcons[name];
          return <button key={name} aria-label={name} aria-pressed={preset === name}
            onClick={() => onChange({ ...value, ...looks[name] })}>
            <Icon />{name}{preset === name && <Check />}
          </button>;
        })}
      </div>
      <div className="look-controls">
        {segments('theme', 'Theme')}
        {segments('accent', 'Accent')}
        {segments('buttons', 'Button style')}
        {select('corners', 'Button shape')}
        {select('toolbar', 'Toolbar')}
        <label className="sidebar-choice">
          <span>Show folder sidebar</span>
          <input type="checkbox" checked={sidebar} onChange={e => onChange(value, e.currentTarget.checked)} />
        </label>
        {select('text', 'Text size')}
        {select('density', 'Result spacing')}
        {select('dividers', 'Row dividers')}
      </div>
      <div className="look-sample">
        <div className="sample-title">Live preview <span aria-live="polite">{preset}</span></div>
        <Preview {...value} />
      </div>
    </div>
    <div className="dialog-actions">
      <button onClick={() => onChange(defaults, false)}><RotateCcw />Restore defaults</button>
      <span className="spacer" />
      <button className="secondary" onClick={onClose}>Cancel</button>
      <button className="primary" onClick={onApply}>Apply</button>
    </div>
  </SearchDialog>;
}

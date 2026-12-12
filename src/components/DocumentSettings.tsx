import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Database, ScanText, Trash2, RefreshCw, Brain, Folder, Check } from 'lucide-react';
import { SearchDialog } from './SearchTools';
import { limits, type PerformanceSettings } from '../performance';
import { fileSize } from './ResultActions';

type Tools = { languages: string[]; pdf: boolean };
type Progress = { entries: number; ready: string[]; files: number; waiting: boolean; paused: boolean; documents: number; bytes: number; watching: number; running: boolean; checked: number; updated: number; skipped: number; error: string };
const names: Record<string, string> = { eng: 'English', deu: 'German', fra: 'French', spa: 'Spanish', tur: 'Turkish' };

export function DocumentSettings({ roots, indexed, folders, watching, language, settings, onApply, onClear, onClose, onManage }: {
  roots: string[]; indexed: boolean; folders: string[]; watching: string[]; language: string;
  settings: PerformanceSettings;
  onApply: (index: boolean, auto: boolean, language: string, options: PerformanceSettings) => Promise<void>;
  onManage: (action: 'refresh' | 'forget' | 'pause' | 'rebuild', path: string) => Promise<void>;
  onClear: () => void; onClose: () => void;
}) {
  const [options, setOptions] = useState(settings);
  const [index, setIndex] = useState(indexed);
  const [auto, setAuto] = useState(indexed && roots.every(p => watching.includes(p)));
  const [ocr, setOcr] = useState(language);
  const [tools, setTools] = useState<Tools>();
  const [confirm, setConfirm] = useState('');
  const [message, setMessage] = useState('');
  const [working, setWorking] = useState(false);
  const [packs, setPacks] = useState({ compact: false, precision: false });
  const [stats, setStats] = useState<Progress>();
  useEffect(() => {
    let active = true;
    invoke<Tools>('document_tools').then(value => {
      if (active && value) {
        setTools(value);
        if (!value.languages.includes(language)) setOcr('');
      }
    }).catch(e => { if (active) setMessage(String(e)); });
    invoke<typeof packs>('model_packs').then(data => { if (active && data) setPacks(data); }).catch(e => setMessage(String(e)));
    const poll = () => invoke<Progress>('index_status').then(p => {
      if (active) setStats(p);
    }).catch(e => { if (active) setMessage(String(e)); });
    poll();
    const timer = setInterval(poll, 1200);
    return () => { active = false; clearInterval(timer); };
  }, [language]);

  async function run(job: () => Promise<void>) {
    if (working) return;
    setWorking(true);
    setMessage('');
    try { await job(); }
    catch (e) { setMessage(String(e)); }
    finally { setConfirm(''); setWorking(false); }
  }

  function clear() {
    if (confirm !== '*') { setConfirm('*'); return; }
    run(async () => {
      await invoke('clear_document_index');
      setIndex(false);
      setAuto(false);
      onClear();
      setStats(undefined);
      setMessage('Index cleared for all folders.');
    });
  }

  function manage(action: 'refresh' | 'forget' | 'pause' | 'rebuild', path: string) {
    if (action === 'forget' || action === 'rebuild') {
      if (confirm !== action + path) { setConfirm(action + path); return; }
    }
    run(async () => {
      await onManage(action, path);
      if (roots.includes(path)) {
        if (action === 'forget') setIndex(false);
        if (action === 'pause' || action === 'forget') setAuto(false);
      }
      setMessage(action === 'forget' ? 'Removed from the index.' : action === 'pause' ? 'Automatic updates paused.' : 'Refresh started.');
    });
  }

  function importPack() {
    run(async () => {
      const source = await open({ multiple: false, directory: false, filters: [{ name: 'Tapp Find model', extensions: ['tappmodel'] }] });
      if (source) {
        const model = await invoke<'compact' | 'precision'>('import_model', { source });
        setPacks(current => ({ ...current, [model]: true }));
        setOptions(current => ({ ...current, model }));
        setMessage('Model verified. Choose Apply to use it.');
      }
    });
  }

  return <SearchDialog title="Index & OCR" onClose={onClose} className="document-settings">
    <section>
      <label><Database />Local index
        <input type="checkbox" aria-label="Local index" disabled={!roots.length || working}
          checked={index} onChange={e => { setIndex(e.target.checked); setAuto(false); }} />
      </label>
      <div className="index-folders">{roots.map(path => <div key={path}>{path}</div>)}</div>
      {index && <label className="auto-update">Update automatically
        <input type="checkbox" aria-label="Update automatically" checked={auto} disabled={working}
          onChange={e => setAuto(e.target.checked)} /></label>}
      <p>{index && auto ? 'Build a local snapshot and track file changes while the app is open. Background indexing skips OCR, hidden items, packages, links and trash.' :
        'Index visible filenames and metadata first, then supported document text. Choose Local for indexed results or Hybrid for a fresh scan.'}</p>
      <p>Paths, text and search vectors are stored unencrypted on this device. Switching off indexing keeps existing data.</p>
      <label className="live-setting">Search as you type
        <select aria-label="Search as you type" value={options.live}
          onChange={e => setOptions({ ...options, live: Number(e.target.value) })}>
          {limits.live.map(n => <option key={n} value={n}>{n ? 'After ' + n + ' ms' : 'Off'}</option>)}
        </select>
      </label>
      {!!options.live && <p>Preview up to 100 local matches after 3 characters in indexed folders. Enter runs the selected mode.</p>}
      {stats && <div className="index-progress" role="status">
        <b>{(stats.entries ?? 0).toLocaleString()} entries · {stats.documents.toLocaleString()} documents · {fileSize(stats.bytes)}</b>
        <span>{stats.paused ? 'Paused' : stats.waiting ? 'Waiting for idle' : stats.running ? 'Updating…' : stats.watching ? 'Watching ' + stats.watching + ' folders' : 'Idle'}</span>
        {(stats.running || stats.paused) && <button disabled={working} onClick={() => run(async () => {
          await invoke('pause_indexing', { paused: !stats.paused });
          setStats({ ...stats, paused: !stats.paused });
        })}>{stats.paused ? 'Resume' : 'Pause indexing'}</button>}
        {!!(stats.files || stats.checked) && <small>{(stats.files ?? 0).toLocaleString()} entries checked · {stats.checked} documents · {stats.updated} updated · {stats.skipped} skipped</small>}
        {stats.error && <small>{stats.error}</small>}
      </div>}
      {folders.length > 0 && <div className="managed-folders">
        {folders.map(path => <div key={path} className="managed-path">
          <Folder /><span title={path}>{path}<small>{(watching.includes(path) ? 'Automatic' : 'Manual') + (stats?.ready?.includes(path)
            ? (stats.running ? ' · Filenames ready' : ' · Ready')
            : (stats?.running ? ' · Building' : ' · Refresh to build'))}</small></span>
          {watching.includes(path) && <button disabled={working} onClick={() => manage('pause', path)}>Pause</button>}
          <button title="Refresh now" aria-label={'Refresh ' + path} disabled={working} onClick={() => manage('refresh', path)}><RefreshCw /></button>
          <button title="Discard and rebuild this folder’s index" aria-label={'Rebuild ' + path} disabled={working}
            onClick={() => manage('rebuild', path)}>{confirm === 'rebuild' + path ? 'Confirm' : 'Rebuild'}</button>
          <button title="Remove folder and its indexed text" aria-label={'Remove from index ' + path} disabled={working}
            onClick={() => manage('forget', path)}>{confirm === 'forget' + path ? 'Confirm' : <Trash2 />}</button>
        </div>)}
      </div>}
      <details className="index-options">
        <summary>Performance &amp; exclusions</summary>
        <label>Index when Tapp Find is idle
          <input type="checkbox" checked={options.idle} onChange={e => setOptions({ ...options, idle: e.target.checked })} />
        </label>
        {options.idle && <p>Wait for five seconds without typing or clicking in Tapp Find before indexing.</p>}
        {(['workers', 'cache_mib', 'storage_mib'] as const).map(key => <label key={key}>
          {{ workers: 'Document readers', cache_mib: 'SQLite cache per connection', storage_mib: 'Index storage budget' }[key]}
          <select value={options[key]} onChange={e => setOptions({ ...options, [key]: Number(e.target.value) })}>
            {limits[key].map(n => <option key={n} value={n}>{n}{key === 'workers' ? '' : ' MiB'}</option>)}
          </select>
        </label>)}
        <p>One worker builds filenames first. If the text cache fills, search uncached documents with Hybrid. Fewer document readers reduce peak memory. Clear the index to reclaim space.</p>
        <label>Exclude folder names<input type="text" maxLength={1000} value={options.folders} placeholder="build, node_modules"
          onChange={e => setOptions({ ...options, folders: e.target.value })} /></label>
        <label>Exclude file patterns<input type="text" maxLength={1000} value={options.patterns} placeholder="*.tmp, *.bak, draft-?.pdf"
          onChange={e => setOptions({ ...options, patterns: e.target.value })} /></label>
        <p>Use commas to separate names or patterns. Changes refresh indexed folders. Hybrid and Thorough can still find excluded files.</p>
      </details>
      <button className="clear-index" disabled={working} onClick={clear}><Trash2 />
        {confirm === '*' ? 'Confirm deletion for all folders' : 'Clear entire index'}</button>
      {message && <p role="status">{message}</p>}
    </section>
    <section>
      <label><Brain />Offline model
        <select aria-label="Offline model" value={options.model} onChange={e => setOptions({ ...options, model: e.target.value })}>
          <option value="auto">Automatic</option>
          <option value="compact" disabled={!packs.compact}>Compact · 140 MiB</option>
          <option value="precision" disabled={!packs.precision}>Precision · 505 MiB</option>
        </select>
      </label>
      {packs.compact || packs.precision ? <>
        <p><Check />Installed · {[packs.compact && 'Compact', packs.precision && 'Precision'].filter(Boolean).join(' and ')}</p>
        <p>Automatic prefers Compact. Precision compares the best passages again using full-precision weights.</p>
      </> : <p>Smart uses multilingual keywords. Import a Tapp Find model to add meaning and cross-language matches offline.</p>}
      <button className="secondary" disabled={working} onClick={importPack}>Import model…</button>
    </section>
    <section>
      <label><ScanText />Text recognition
        <select aria-label="OCR language" disabled={!tools?.languages.length} value={ocr} onChange={e => setOcr(e.target.value)}>
          <option value="">{tools ? 'Off' : 'Checking…'}</option>
          {tools?.languages.map(code => <option key={code} value={code}>{names[code] || code}</option>)}
        </select>
      </label>
      <p>Local OCR for images{tools?.pdf ? ' and PDF pages without text' : ''}. This choice lasts for this session.</p>
      {tools && !tools.languages.length && <p>Install Tesseract and a language pack to enable OCR.</p>}
      {tools && !tools.pdf && <p>Install Poppler for scanned PDF pages.</p>}
    </section>
    <div className="dialog-actions">
      <button onClick={onClose}>Cancel</button>
      <button className="primary" disabled={working} onClick={() => run(() => onApply(index, auto, ocr, options))}>Apply</button>
    </div>
  </SearchDialog>;
}

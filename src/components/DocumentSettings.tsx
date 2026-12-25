import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Database, ScanText, Trash2, RefreshCw, Brain, Folder, Check } from 'lucide-react';
import { SearchDialog } from './SearchTools';
import { applyPreset, currentPreset, limits, presetNames, type PerformanceSettings } from '../performance';
import { budgetLabel, indexStorage } from '../indexStorage';

type Tools = { languages: string[]; pdf: boolean };
type IndexConfirmation = { action: 'clear' } | { action: 'forget' | 'rebuild'; path: string };
type Progress = { entries: number; ready: string[]; files: number; waiting: boolean; paused: boolean; documents: number; bytes: number; watching: number; running: boolean; checked: number; updated: number; skipped: number; error: string };
const names: Record<string, string> = { eng: 'English', deu: 'German', fra: 'French', spa: 'Spanish', tur: 'Turkish' };

// An untouched group of folders may have different settings. Preserve those
// differences until the user explicitly sets a value for the whole selection.
function GroupCheckbox({ name, paths, roots, value, onChange }: {
  name: string; paths: string[]; roots: string[]; value?: boolean; onChange: (checked: boolean) => void;
}) {
  const all = roots.length > 0 && roots.every(path => paths.includes(path));
  const mixed = value === undefined && !all && roots.some(path => paths.includes(path));
  return <input type="checkbox" aria-label={name} disabled={!roots.length}
    ref={el => { if (el) el.indeterminate = mixed; }} checked={value ?? all}
    onChange={e => onChange(e.target.checked)} />;
}

export function DocumentSettings({ roots, indexed, folders, watching, language, settings, onApply, onClear, onClose, onRefreshAll, onManage }: {
  roots: string[]; indexed: boolean; folders: string[]; watching: string[]; language: string;
  settings: PerformanceSettings;
  onApply: (index: boolean | undefined, auto: boolean | undefined, language: string, options: PerformanceSettings) => Promise<void>;
  onRefreshAll: () => Promise<void>;
  onManage: (action: 'refresh' | 'forget' | 'pause' | 'rebuild', path: string) => Promise<void>;
  onClear: () => void; onClose: () => void;
}) {
  const [options, setOptions] = useState(settings);
  const preset = currentPreset(options);
  const [indexChange, setIndex] = useState<boolean>();
  const [autoChange, setAuto] = useState<boolean>();
  const index = indexChange ?? indexed;
  const auto = autoChange ?? (index && roots.every(p => watching.includes(p)));
  const [ocr, setOcr] = useState(language);
  const [tools, setTools] = useState<Tools>();
  const [confirm, setConfirm] = useState<IndexConfirmation | null>(null);
  const [message, setMessage] = useState('');
  const [error, setError] = useState('');
  const [working, setWorking] = useState(false);
  const actionTrigger = React.useRef<HTMLButtonElement | null>(null);
  function requestConfirmation(trigger: HTMLButtonElement, action: IndexConfirmation) {
    actionTrigger.current = trigger;
    setConfirm(action);
  }
  React.useLayoutEffect(() => {
    if (confirm || working || !actionTrigger.current) return;
    const trigger = actionTrigger.current;
    actionTrigger.current = null;
    if (trigger.isConnected) trigger.focus({ preventScroll: true });
    else document.querySelector<HTMLButtonElement>('.document-settings .dialog-close')?.focus();
  }, [confirm, working]);
  const [packs, setPacks] = useState({ compact: false, precision: false });
  const [stats, setStats] = useState<Progress>();
  const storage = stats ? indexStorage(stats.bytes, settings.storage_mib) : null;
  const budgetChanged = options.storage_mib !== settings.storage_mib;
  const [revision, reload] = React.useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    let active = true;
    invoke<Tools>('document_tools').then(value => {
      if (active && value) {
        setTools(value);
        if (!value.languages.includes(language)) setOcr('');
      }
    }).catch(e => { if (active) setMessage(String(e)); });
    invoke<typeof packs>('model_packs').then(data => { if (active && data) setPacks(data); }).catch(e => setMessage(String(e)));
    return () => { active = false; };
  }, [language]);
  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = () => invoke<Progress>('index_status').then(p => {
      if (active) setStats(p);
    }).catch(e => { if (active) setMessage(String(e)); }).finally(() => {
      if (active) timer = setTimeout(poll, 1500);
    });
    poll();
    return () => { active = false; clearTimeout(timer); };
  }, [revision]);

  async function run(job: () => Promise<void>) {
    if (working) return;
    // Disabled controls lose keyboard focus while a request is in flight.
    // A confirmation already remembers the original folder or index button.
    if (!confirm) actionTrigger.current = document.activeElement?.closest<HTMLButtonElement>('.document-settings button') ?? null;
    setWorking(true);
    setMessage('');
    setError('');
    try { await job(); }
    catch (e) { setError(String(e)); }
    finally { setConfirm(null); setWorking(false); }
  }

  function clear() {
    run(async () => {
      await invoke('clear_document_index');
      setIndex(undefined);
      setAuto(undefined);
      onClear();
      setStats(undefined);
      reload();
      setMessage('Index cleared for all folders.');
    });
  }

  function manage(action: 'refresh' | 'forget' | 'pause' | 'rebuild', path: string) {
    run(async () => {
      await onManage(action, path);
      reload();
      if (roots.includes(path)) {
        if (action === 'forget') setIndex(undefined);
        if (action === 'pause' || action === 'forget') setAuto(undefined);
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

  return <SearchDialog title="Index & OCR" onClose={onClose} className="document-settings" busy={working}>
    <div className="document-scroll">
      <fieldset disabled={working || !!confirm}>
        <section className="index-storage" aria-label="Index storage">
          <div className="storage-heading">
            <strong>Index storage</strong>
            {storage && <span>{storage.used} of {storage.budget} used</span>}
          </div>
          {storage && <>
            <div className="storage-meter" role="meter" aria-label="Index storage used"
              aria-valuenow={Math.min(storage.percent, 100)} aria-valuemin={0} aria-valuemax={100}
              aria-valuetext={storage.used + ' of ' + storage.budget + ' used'} data-warning={storage.ratio >= .9}>
              <span style={{ width: Math.min(100, storage.ratio * 100) + '%' }} />
            </div>
            <div className="storage-summary">
              <span>{storage.percent}% used · {storage.remaining}</span>
              <span>All folders</span>
            </div>
          </>}
          <label>Index storage budget
            <select aria-label="Index storage budget" value={options.storage_mib}
              onChange={e => setOptions({ ...options, storage_mib: Number(e.target.value) })}>
              {limits.storage_mib.map(n => <option key={n} value={n}>{budgetLabel(n)}</option>)}
            </select>
          </label>
          {budgetChanged && <p>{options.storage_mib > settings.storage_mib ?
            'Apply to raise the limit and refresh all enabled folders.' :
            'A lower limit restricts growth. It does not shrink the existing index.'}</p>}
          {stats && <div className="index-progress" role="status">
            <b>{(stats.entries ?? 0).toLocaleString()} entries · {stats.documents.toLocaleString()} documents</b>
            <span>{stats.paused ? 'Paused' : stats.waiting ? 'Waiting for activity or memory use to drop' : stats.running ? 'Updating…' : stats.watching ? 'Watching ' + stats.watching + (stats.watching === 1 ? ' folder' : ' folders') : 'Idle'}</span>
            {(stats.running || stats.paused) && <button onClick={() => run(async () => {
              await invoke('pause_indexing', { paused: !stats.paused });
              setStats({ ...stats, paused: !stats.paused });
              reload();
            })}>{stats.paused ? 'Resume' : 'Pause indexing'}</button>}
            {!!(stats.files || stats.checked) && <small>{(stats.files ?? 0).toLocaleString()} entries checked · {stats.checked} documents · {stats.updated} updated · {stats.skipped} skipped</small>}
            {stats.error && <small className="index-warning">{stats.error}</small>}
          </div>}
          {folders.length > 0 && <div className="managed-folders">
            {folders.map(path => <div key={path} className="managed-path">
              <div className="managed-title"><Folder /><span title={path}>{path}<small>{(watching.includes(path) ? 'Automatic' : 'Manual') + (stats?.ready?.includes(path)
                ? (stats.running ? ' · Filenames ready' : ' · Ready')
                : (stats?.running ? ' · Building' : ' · Refresh to build'))}</small></span></div>
              {watching.includes(path) && <button onClick={() => manage('pause', path)}>Pause</button>}
              <button disabled={budgetChanged} title="Refresh now" aria-label={'Refresh ' + path} onClick={() => manage('refresh', path)}><RefreshCw />Refresh</button>
              <button disabled={budgetChanged} title="Discard and rebuild this folder’s index" aria-label={'Rebuild ' + path}
                onClick={e => requestConfirmation(e.currentTarget, { action: 'rebuild', path })}>Rebuild</button>
              <button title="Remove folder and its indexed text" aria-label={'Remove from index ' + path}
                onClick={e => requestConfirmation(e.currentTarget, { action: 'forget', path })}><Trash2 />Remove</button>
            </div>)}
          </div>}
          <div className="index-actions">
            <button disabled={!folders.length || budgetChanged} onClick={() => run(async () => {
              await onRefreshAll();
              reload();
              setMessage('Refreshing all enabled folders.');
            })}><RefreshCw />Refresh all</button>
            <button className="clear-index" onClick={e => requestConfirmation(e.currentTarget, { action: 'clear' })}>
              <Trash2 />Clear entire index</button>
          </div>
          <p>Removing a folder frees space inside the index. Clearing the entire index returns disk space and stops indexing. Your files stay in place.</p>
        </section>
        <section>
          <label><Database />Local index
            <GroupCheckbox name="Local index" roots={roots} paths={folders} value={indexChange}
              onChange={enabled => { setIndex(enabled); setAuto(enabled ? undefined : false); }} />
          </label>
          <div className="index-folders">{roots.map(path => <div key={path}>{path}</div>)}</div>
          {index && <label className="auto-update">Update automatically
            <GroupCheckbox name="Update automatically" roots={roots} paths={watching} value={autoChange}
              onChange={setAuto} /></label>}
          <p>{index && auto ? 'Build a local snapshot and track file changes while the app is open. Background indexing skips OCR, hidden items, packages, links and trash.' :
            'Index visible filenames and metadata first, then supported document text. Choose Local for indexed results or Hybrid for a fresh scan.'}</p>
          <p>Paths, text and search vectors are stored unencrypted on this device. Switching off indexing keeps existing data.</p>
          <div className="resource-presets" role="group" aria-label="Performance preset">
            {presetNames.map(name => <button key={name} type="button" aria-pressed={preset === name}
              onClick={() => setOptions(applyPreset(options, name))}>{name}</button>)}
          </div>
          <p>{preset === 'Eco' ? 'Index when idle and use less memory.' :
            preset === 'Balanced' ? 'Pause indexing during searches to keep the app responsive.' :
            preset === 'Performance' ? 'Index during searches and keep the last model warm for up to 30 seconds. Uses more memory.' :
            'Custom settings.'} {options.workers} {options.workers === 1 ? 'reader' : 'readers'} · {options.cache_mib} MiB per connection</p>
          <label className="live-setting">Show search statistics
            <input type="checkbox" checked={options.statistics}
              onChange={e => setOptions({ ...options, statistics: e.target.checked })} />
          </label>
          <label className="live-setting">Search as you type
            <select aria-label="Search as you type" value={options.live}
              onChange={e => setOptions({ ...options, live: Number(e.target.value) })}>
              {limits.live.map(n => <option key={n} value={n}>{n ? 'After ' + n + ' ms' : 'Off'}</option>)}
            </select>
          </label>
          {!!options.live && <p>Preview up to 100 local matches after 3 characters in indexed folders. Enter runs the selected mode.</p>}
          <details className="index-options">
            <summary>Performance &amp; exclusions</summary>
            <label>Index when Tapp Find is idle
              <input type="checkbox" checked={options.idle} onChange={e => setOptions({ ...options, idle: e.target.checked, continuous: false })} />
            </label>
            {options.idle && <p>Wait for five seconds without typing or clicking in Tapp Find before indexing.</p>}
            <label>Pause indexing during searches
              <input type="checkbox" disabled={options.idle} checked={!options.continuous}
                onChange={e => setOptions({ ...options, continuous: !e.target.checked })} />
            </label>
            {(['workers', 'cache_mib'] as const).map(key => <label key={key}>
              {{ workers: 'Document readers', cache_mib: 'SQLite cache per connection' }[key]}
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
          <button className="secondary" onClick={importPack}>Import model…</button>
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
      </fieldset>
    </div>
    {confirm && !working ? <div key="confirm" className="dialog-actions index-confirm" role="group" aria-label="Confirm index change">
      <p role="alert">{confirm.action === 'clear' ? 'Clear cached data and stop indexing all folders?' :
        (confirm.action === 'rebuild' ? 'Discard and rebuild the index for ' : 'Remove cached data and stop indexing ') +
          confirm.path + '?'} Your original files will stay in place.</p>
      <button type="button" autoFocus onClick={() => setConfirm(null)}>Keep index</button>
      <button type="button" className="stop" onClick={() => confirm.action === 'clear' ? clear() : manage(confirm.action, confirm.path)}>
        {confirm.action === 'clear' ? 'Confirm deletion for all folders' :
          confirm.action === 'rebuild' ? 'Confirm rebuild' : 'Confirm removal'}
      </button>
    </div> : <div className="dialog-actions">
      {error ? <span role="alert">{error}</span> :
        <span role="status">{working ? 'Working…' : message || 'Folder actions, clearing the index and imports take effect immediately.'}</span>}
      <button type="button" disabled={working} onClick={onClose}>Cancel</button>
      <button type="button" className="primary" disabled={working}
        onClick={() => run(() => onApply(indexChange, autoChange, ocr, options))}>Apply</button>
    </div>}
  </SearchDialog>;
}

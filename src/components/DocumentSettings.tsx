import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Database, ScanText, Trash2, RefreshCw, Brain, Folder, Check } from 'lucide-react';
import { SearchDialog } from './SearchTools';
import { fileSize } from './ResultActions';

type Tools = { languages: string[]; pdf: boolean };
type Progress = { documents: number; bytes: number; watching: number; running: boolean; checked: number; updated: number; skipped: number; error: string };
const names: Record<string, string> = { eng: 'English', deu: 'German', fra: 'French', spa: 'Spanish', tur: 'Turkish' };

export function DocumentSettings({ roots, indexed, folders, watching, language, onApply, onClear, onClose, onManage }: {
  roots: string[]; indexed: boolean; folders: string[]; watching: string[]; language: string;
  onApply: (index: boolean, auto: boolean, language: string) => Promise<void>;
  onManage: (action: 'refresh' | 'forget' | 'pause', path: string) => Promise<void>;
  onClear: () => void; onClose: () => void;
}) {
  const [index, setIndex] = useState(indexed);
  const [auto, setAuto] = useState(indexed && roots.every(p => watching.includes(p)));
  const [ocr, setOcr] = useState(language);
  const [tools, setTools] = useState<Tools>();
  const [confirm, setConfirm] = useState('');
  const [message, setMessage] = useState('');
  const [working, setWorking] = useState(false);
  const [model, setModel] = useState(false);
  const [stats, setStats] = useState<Progress>();
  useEffect(() => {
    let active = true;
    invoke<Tools>('document_tools').then(value => {
      if (active && value) {
        setTools(value);
        if (!value.languages.includes(language)) setOcr('');
      }
    }).catch(e => { if (active) setMessage(String(e)); });
    invoke<boolean>('model_installed').then(ok => { if (active) setModel(!!ok); }).catch(e => setMessage(String(e)));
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

  function manage(action: 'refresh' | 'forget' | 'pause', path: string) {
    if (action === 'forget' && confirm !== path) { setConfirm(path); return; }
    run(async () => {
      await onManage(action, path);
      if (roots.includes(path)) {
        if (action === 'forget') setIndex(false);
        if (action !== 'refresh') setAuto(false);
      }
      setMessage(action === 'forget' ? 'Removed from the index.' : action === 'pause' ? 'Automatic updates paused.' : 'Refresh started.');
    });
  }

  function importPack() {
    run(async () => {
      const source = await open({ multiple: false, directory: false, filters: [{ name: 'Tapp Find model', extensions: ['tappmodel'] }] });
      if (source) { await invoke('import_model', { source }); setModel(true); }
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
      <p>{index && auto ? 'Applying starts a scan of visible documents. Changes are tracked while the app is open. Background scans skip OCR, trash and packages.' :
        'Reuse text during content searches. Enable automatic updates to index visible documents in advance.'}</p>
      <p>Paths, text and search vectors are stored unencrypted on this device. Switching off indexing keeps existing data.</p>
      {stats && <div className="index-progress" role="status">
        <b>{stats.documents.toLocaleString()} documents · {fileSize(stats.bytes)}</b>
        <span>{stats.running ? 'Updating…' : stats.watching ? 'Watching ' + stats.watching + ' folders' : 'Idle'}</span>
        {!!stats.checked && <small>{stats.checked} checked · {stats.updated} updated · {stats.skipped} skipped</small>}
        {stats.error && <small>{stats.error}</small>}
      </div>}
      {folders.length > 0 && <div className="managed-folders">
        {folders.map(path => <div key={path} className="managed-path">
          <Folder /><span title={path}>{path}<small>{watching.includes(path) ? 'Automatic' : 'On search'}</small></span>
          {watching.includes(path) && <button disabled={working} onClick={() => manage('pause', path)}>Pause</button>}
          <button title="Refresh now" aria-label={'Refresh ' + path} disabled={working} onClick={() => manage('refresh', path)}><RefreshCw /></button>
          <button title="Remove folder and its indexed text" aria-label={'Remove from index ' + path} disabled={working}
            onClick={() => manage('forget', path)}>{confirm === path ? 'Confirm' : <Trash2 />}</button>
        </div>)}
      </div>}
      <button className="clear-index" disabled={working} onClick={clear}><Trash2 />
        {confirm === '*' ? 'Confirm deletion for all folders' : 'Clear entire index'}</button>
      {message && <p role="status">{message}</p>}
    </section>
    <section>
      <label><Brain />Search by meaning</label>
      {model ? <p><Check />Multilingual model installed · offline</p> : <>
        <p>Download Tapp-Find-Multilingual-v1.tappmodel from the GitHub release. Import it once to search for related passages in multiple languages.</p>
        <button className="secondary" disabled={working} onClick={importPack}>Import model…</button>
      </>}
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
      <button className="primary" disabled={working} onClick={() => run(() => onApply(index, auto, ocr))}>Apply</button>
    </div>
  </SearchDialog>;
}

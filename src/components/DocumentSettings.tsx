import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Database, ScanText, Trash2 } from 'lucide-react';
import { SearchDialog } from './SearchTools';

type Tools = { languages: string[]; pdf: boolean };
const names: Record<string, string> = { eng: 'English', deu: 'German', fra: 'French', spa: 'Spanish', tur: 'Turkish' };

export function DocumentSettings({ roots, indexed, language, onApply, onClear, onClose }: {
  roots: string[]; indexed: boolean; language: string;
  onApply: (index: boolean, language: string) => void;
  onClear: () => void; onClose: () => void;
}) {
  const [index, setIndex] = useState(indexed);
  const [ocr, setOcr] = useState(language);
  const [tools, setTools] = useState<Tools>();
  const [confirm, setConfirm] = useState(false);
  const [message, setMessage] = useState('');
  const [clearing, setClearing] = useState(false);
  useEffect(() => {
    let active = true;
    invoke<Tools>('document_tools').then(value => {
      if (active && value) {
        setTools(value);
        if (!value.languages.includes(language)) setOcr('');
      }
    }).catch(e => { if (active) setMessage(String(e)); });
    return () => { active = false; };
  }, [language]);

  async function clear() {
    if (!confirm) { setConfirm(true); return; }
    setClearing(true);
    try {
      await invoke('clear_document_index');
      setIndex(false);
      onClear();
      setMessage('Index cleared for all folders.');
    } catch (e) { setMessage(String(e)); }
    finally { setConfirm(false); setClearing(false); }
  }

  return <SearchDialog title="Index & OCR" onClose={onClose} className="document-settings">
    <section>
      <label><Database />Local index
        <input type="checkbox" aria-label="Local index" disabled={!roots.length || clearing}
          checked={index} onChange={e => setIndex(e.target.checked)} />
      </label>
      <p>Speed up repeat searches in these folders. Each content search adds new documents it reads and refreshes changed ones.</p>
      <div className="index-folders">{roots.map(path => <div key={path}>{path}</div>)}</div>
      <p>File paths and extracted text are stored unencrypted on this device until cleared. Turning indexing off keeps existing data.</p>
      <button className="clear-index" disabled={clearing} onClick={clear}><Trash2 />
        {confirm ? 'Confirm deletion for all folders' : 'Clear entire index'}</button>
      {message && <p role="status">{message}</p>}
    </section>
    <section>
      <label><ScanText />Text recognition
        <select aria-label="OCR language" disabled={!tools?.languages.length} value={ocr} onChange={e => setOcr(e.target.value)}>
          <option value="">{tools ? 'Off' : 'Checking…'}</option>
          {tools?.languages.map(code => <option key={code} value={code}>{names[code] || code}</option>)}
        </select>
      </label>
      <p>Use local Tesseract for PNG, JPEG, WebP and BMP images{tools?.pdf ? ' and PDF pages without text' : ''}. OCR can slow down a search. This setting lasts for this session.</p>
      {tools && !tools.languages.length && <p>Install Tesseract and a language pack to enable OCR.</p>}
      {tools && !tools.pdf && <p>Install Poppler for scanned PDF pages.</p>}
    </section>
    <div className="dialog-actions">
      <button onClick={onClose}>Cancel</button>
      <button className="primary" disabled={clearing} onClick={() => onApply(index, ocr)}>Apply</button>
    </div>
  </SearchDialog>;
}

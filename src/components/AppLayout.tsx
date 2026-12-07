import React, { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { Search, Folder, Plus, X, Bookmark, Download } from 'lucide-react';
import { parse, packs, validatePattern } from '../parser.mjs';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SearchBar } from './SearchBar';
import { RuleEditor } from './RuleEditor';
import { ResultsList } from './ResultsList';
import { FileDetails } from './FileDetails';

type Rule = { field: string; op: string; value: string };
type Row = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };
type Saved = { name: string; roots: string[]; rules: Rule[] };

export function AppLayout() {
  const [roots, setRoots] = useState<string[]>([]);
  const [text, setText] = useState('');
  const [rules, setRules] = useState<Rule[]>([]);
  const [language, setLanguage] = useState('en');
  const [mode, setMode] = useState('hybrid');
  const [any, setAny] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [packages, setPackages] = useState(false);
  const [sensitive, setSensitive] = useState(false);
  const [depth, setDepth] = useState(100);
  const [advanced, setAdvanced] = useState(false);
  const [rows, setRows] = useState<Row[]>([]);
  const [selected, setSelected] = useState<Row | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState('Ready to search');
  const [notice, setNotice] = useState('');
  const [sort, setSort] = useState('name');
  const [ascending, setAscending] = useState(true);
  const [saved, setSaved] = useState<Saved[]>(() => JSON.parse(localStorage.getItem('myfind-saved') || '[]'));
  const [custom, setCustom] = useState<Record<string, any>>(() => JSON.parse(localStorage.getItem('myfind-languages') || '{}'));
  const [ready, setReady] = useState(false);

  const jobRef = useRef('');
  const inputRef = useRef<HTMLInputElement>(null);
  const allRowsRef = useRef<Row[]>([]);

  // Initialize: set home directory as default root
  useEffect(() => {
    invoke<string>('home').then(h => setRoots([h]));

    let dispose: (() => void) | undefined;
    let active = true;

    listen<any>('search-update', ({ payload }) => {
      if (payload.id !== jobRef.current) return;
      const e = payload.event;

      if (e.type === 'batch') {
        allRowsRef.current.push(...e.rows);
        setRows([...allRowsRef.current]);
        setStatus(`${e.scanned.toLocaleString()} entries checked · ${e.source}`);
      } else {
        setBusy(false);
        setStatus(
          `${e.cancelled ? 'Stopped' : 'Finished'} · ${e.count.toLocaleString()} matches · ${e.seconds.toFixed(1)}s` +
          ` · ${e.skipped} inaccessible entries` +
          (e.limited ? ' · 50,000 result limit reached' : '') +
          (e.warnings.length ? ' · ' + e.warnings.join(' ') : '') +
          (mode === 'fast' ? ' · Indexed coverage only' : '')
        );
      }
    }).then(f => { if (active) { dispose = f; setReady(true); } else f(); });

    return () => { active = false; dispose?.(); };
  }, []);

  // Ctrl/Cmd+F shortcut
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'f') {
        e.preventDefault();
        inputRef.current?.focus();
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, []);

  // Handlers
  const startSearch = async () => {
    let activeRules = rules;
    if (!advanced && text.trim()) {
      const p = parse(text, language, new Date(), custom);
      activeRules = p.rules;
      setRules(activeRules);
      setNotice(p.notice);
    }

    setBusy(true);
    allRowsRef.current = [];
    setRows([]);
    setSelected(null);
    jobRef.current = crypto.randomUUID();
    setStatus('Starting search…');

    try {
      await invoke('search', {
        id: jobRef.current,
        query: { roots, rules: activeRules, mode, any, hidden, packages, case_sensitive: sensitive, max_depth: depth },
      });
    } catch (e) {
      setStatus(String(e));
      setBusy(false);
    }
  };

  const stopSearch = async () => {
    try { await invoke('cancel'); } catch (e) { setStatus(String(e)); }
  };

  const chooseLocation = async () => {
    const p = await open({ directory: true, multiple: true });
    if (p) setRoots(Array.isArray(p) ? p : [p]);
  };

  const addLocation = async () => {
    const p = await open({ directory: true, multiple: true });
    if (p) setRoots([...new Set([...roots, ...(Array.isArray(p) ? p : [p])])]);
  };

  const interpret = () => {
    const p = parse(text, language, new Date(), custom);
    setRules(p.rules);
    setNotice(p.notice);
    setAdvanced(true);
  };

  const importPack = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const input = e.currentTarget;
    try {
      const f = input.files?.[0];
      if (!f) return;
      const p = JSON.parse(await f.text());
      if (!p || typeof p.code !== 'string' || !/^[a-z]{2,3}$/.test(p.code) || typeof p.name !== 'string' || !p.name.trim()) {
        throw Error('Pack needs code and name');
      }
      for (const k of ['pdf', 'images', 'month', 'week', 'large', 'modified', 'created']) {
        validatePattern(p[k], k);
      }
      const next = { ...custom, [p.code]: p };
      setCustom(next);
      localStorage.setItem('myfind-languages', JSON.stringify(next));
      setLanguage(p.code);
      setAdvanced(false);
      setStatus('Language pack imported');
    } catch (e) {
      setStatus(String(e));
    } finally {
      input.value = '';
    }
  };

  const saveSearch = () => {
    const n = [...saved, { name: text || `Search ${saved.length + 1}`, roots, rules }];
    setSaved(n);
    localStorage.setItem('myfind-saved', JSON.stringify(n));
  };

  const exportResults = async () => {
    try {
      const p = await save({ defaultPath: 'tapp-find-results.csv', filters: [{ name: 'CSV', extensions: ['csv'] }] });
      if (p) { await invoke('export_csv', { path: p, rows }); setStatus('Results exported'); }
    } catch (e) { setStatus(String(e)); }
  };

  const revealFile = async (path: string) => {
    try { await revealItemInDir(path); } catch (e) { setStatus(String(e)); }
  };

  return (
    <div className="app">
      {/* Sidebar */}
      <aside>
        <div className="brand">
          <img src={appIcon} alt="Searching calico cat" />
          <div className="brand-name">Tapp Find<small>0.1.4</small></div>
          <div className="brand-subtitle">File &amp; Content Search</div>
        </div>

        <button className="active" onClick={() => inputRef.current?.focus()}>
          <Search /> Search files
        </button>

        <label>LOCATIONS</label>
        {roots.map(p => (
          <div className="location" key={p}>
            <button title={p} onClick={chooseLocation}>
              <Folder /> {p.split(/[\\/]/).filter(Boolean).at(-1) || p}
            </button>
            {roots.length > 1 && (
              <button aria-label="Remove location" onClick={() => setRoots(roots.filter(r => r !== p))}>
                <X />
              </button>
            )}
          </div>
        ))}
        <button onClick={addLocation}><Plus /> Add location</button>

        <label>SAVED SEARCHES</label>
        {saved.map((s, i) => (
          <div className="location" key={i}>
            <button onClick={() => { setRoots(s.roots); setRules(s.rules); setText(s.name); setAdvanced(true); }}>
              <Bookmark /> {s.name}
            </button>
            <button aria-label="Remove saved search" onClick={() => {
              const n = saved.filter((_, j) => i !== j);
              setSaved(n);
              localStorage.setItem('myfind-saved', JSON.stringify(n));
            }}>
              <X />
            </button>
          </div>
        ))}

        <div className="local">Local search.<br />Your files stay on your device.<br />Content search coming soon.</div>
      </aside>

      {/* Main content */}
      <main>
        <SearchBar
          text={text} setText={value => {
            setText(value);
            setAdvanced(false);
            if (!value.trim()) setRules([]);
          }}
          inputRef={inputRef}
          mode={mode} setMode={setMode}
          language={language} setLanguage={setLanguage}
          ready={ready} busy={busy}
          onInterpret={interpret} onStart={startSearch} onStop={stopSearch}
          onChooseLocation={chooseLocation} rootsCount={roots.length}
          notice={notice}
          languages={{ ...packs, ...custom }} onImportPack={importPack}
          advanced={advanced} ruleCount={rules.length} onToggleRules={() => setAdvanced(!advanced)}
        >
          <RuleEditor
            rules={rules} setRules={setRules}
            any={any} setAny={setAny}
            advanced={advanced} setAdvanced={setAdvanced}
            hidden={hidden} setHidden={setHidden}
            packages={packages} setPackages={setPackages}
            sensitive={sensitive} setSensitive={setSensitive}
            depth={depth} setDepth={setDepth}
          />
        </SearchBar>

        <div className="resultsbar">
          <strong>{rows.length.toLocaleString()} results</strong>
          <span />
          <button onClick={saveSearch}><Bookmark /> Save search</button>
          <button disabled={!rows.length} onClick={exportResults}><Download /> Export</button>
        </div>

        <div className="results">
          <ResultsList
            rows={rows} sort={sort} ascending={ascending} setSort={setSort} setAscending={setAscending}
            selected={selected} setSelected={setSelected} busy={busy}
            onReveal={revealFile} searchId={jobRef.current}
          />

          {selected && <FileDetails file={selected} onClose={() => setSelected(null)} onReveal={revealFile} onError={setStatus} />}
        </div>

        <footer role="status">{status}</footer>
      </main>
    </div>
  );
}

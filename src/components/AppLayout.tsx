import React, { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { Search, X, Bookmark, Download, List, PanelRight } from 'lucide-react';
import { parse, packs, validatePattern } from '../parser.mjs';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SearchBar } from './SearchBar';
import { RuleEditor } from './RuleEditor';
import { ResultsList } from './ResultsList';
import { FileDetails } from './FileDetails';
import { FolderLocations } from './FolderLocations';
import { FileActions } from './ResultActions';
import { readFolders, uniqueFolders, pathKey, containingFolder, FOLDER_LIMIT } from '../locations.mjs';

type Rule = { field: string; op: string; value: string };
type Row = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };
type Saved = { name: string; roots: string[]; rules: Rule[] };

export function AppLayout() {
  const [roots, setRoots] = useState<string[]>(() => readFolders('myfind-roots', Infinity));
  const [favorites, setFavorites] = useState<string[]>(() => readFolders('myfind-favorites'));
  const [recent, setRecent] = useState<string[]>(() => readFolders('myfind-recent'));
  const [filter, setFilter] = useState('');
  const [compact, setCompact] = useState(() => localStorage.getItem('myfind-compact') === 'true');
  const [showDetails, setShowDetails] = useState(true);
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
  const jobModeRef = useRef(mode);
  const inputRef = useRef<HTMLInputElement>(null);
  const allRowsRef = useRef<Row[]>([]);

  // Initialize: set home directory as default root
  useEffect(() => {
    invoke<string>('home').then(h => setRoots(current => current.length ? current : h ? [h] : []))
      .catch(e => setStatus(String(e)));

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
          (jobModeRef.current === 'fast' ? ' · Indexed coverage only' : '')
        );
      }
    }).then(f => { if (active) { dispose = f; setReady(true); } else f(); })
      .catch(e => setStatus(String(e)));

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
    if (busy || !ready) return;
    if (!roots.length) { setStatus('Choose at least one search folder.'); return; }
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
    setFilter('');
    jobModeRef.current = mode;
    jobRef.current = crypto.randomUUID();
    setStatus('Starting search…');

    try {
      await invoke('search', {
        id: jobRef.current,
        query: { roots, rules: activeRules, mode, any, hidden, packages, case_sensitive: sensitive, max_depth: depth },
      });
      rememberFolders(roots);
    } catch (e) {
      setStatus(String(e));
      setBusy(false);
    }
  };

  const stopSearch = async () => {
    try { await invoke('cancel'); } catch (e) { setStatus(String(e)); }
  };

  const persist = (key: string, value: unknown) => {
    try { localStorage.setItem(key, JSON.stringify(value)); }
    catch { setStatus('Your changes work for this session, but could not be saved.'); }
  };
  const rememberFolders = (paths: string[]) => {
    const next = uniqueFolders([...paths, ...recent], FOLDER_LIMIT);
    setRecent(next); persist('myfind-recent', next);
  };
  const selectFolders = (paths: string[]) => {
    const next = uniqueFolders(paths);
    if (!next.length) return;
    setRoots(next); persist('myfind-roots', next);
    rememberFolders(next);
  };
  const pickFolders = async (append = false) => {
    try {
      const paths = await open({ directory: true, multiple: true, defaultPath: roots[0], title: 'Choose search folders' });
      if (paths) selectFolders([...(append ? roots : []), ...(Array.isArray(paths) ? paths : [paths])]);
    } catch (e) { setStatus(String(e)); }
  };
  const chooseLocation = () => pickFolders();
  const addLocation = () => pickFolders(true);
  const toggleFavorite = (path: string) => {
    const exists = favorites.some(p => pathKey(p) === pathKey(path));
    if (!exists && favorites.length >= FOLDER_LIMIT) { setStatus('You can keep up to 10 favorite folders. Remove one to add another.'); return; }
    const next = exists ? favorites.filter(p => pathKey(p) !== pathKey(path)) : [...favorites, path];
    setFavorites(next); persist('myfind-favorites', next);
  };
  const addFavorite = async () => {
    try {
      const path = await open({ directory: true, multiple: false, defaultPath: roots[0], title: 'Add a favorite folder' });
      if (typeof path === 'string' && !favorites.some(p => pathKey(p) === pathKey(path))) toggleFavorite(path);
    } catch (e) { setStatus(String(e)); }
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
  const actions: FileActions = {
    onOpen: async path => { try { await invoke('open_item', { path }); } catch (e) { setStatus(String(e)); } },
    onReveal: revealFile,
    onCopy: async text => { try { await navigator.clipboard.writeText(text); setStatus('Copied to clipboard'); } catch (e) { setStatus(String(e)); } },
    onUseFolder: file => { selectFolders([file.kind === 'folder' ? file.path : containingFolder(file.path)]); inputRef.current?.focus(); },
    onFavoriteFolder: file => {
      const path = file.kind === 'folder' ? file.path : containingFolder(file.path);
      if (favorites.some(p => pathKey(p) === pathKey(path))) setStatus('This folder is already a favorite.');
      else toggleFavorite(path);
    },
    onRemove: file => { allRowsRef.current = allRowsRef.current.filter(r => r.path !== file.path); setRows([...allRowsRef.current]); setSelected(null); },
    revealLabel: /Mac/.test(navigator.platform) ? 'Reveal in Finder' : /Win/.test(navigator.platform) ? 'Show in Explorer' : 'Reveal in folder',
  };
  const filteredRows = React.useMemo(() => {
    const term = filter.toLocaleLowerCase();
    return term ? rows.filter(r => r.path.toLocaleLowerCase().includes(term)) : rows;
  }, [rows, filter]);

  return (
    <div className={'app' + (compact ? ' compact' : '')}>
      {/* Sidebar */}
      <aside>
        <div className="brand">
          <img src={appIcon} alt="Searching calico cat" />
          <div className="brand-name">Tapp Find<small>1.0</small></div>
          <div className="brand-subtitle">File &amp; Content Search</div>
        </div>

        <button className="active" onClick={() => inputRef.current?.focus()}>
          <Search /> Search files
        </button>

        <FolderLocations roots={roots} favorites={favorites} recent={recent}
          onChoose={chooseLocation} onAdd={addLocation} onAddFavorite={addFavorite}
          onSelect={selectFolders} onFavorite={toggleFavorite}
          onClearRecent={() => { setRecent([]); persist('myfind-recent', []); }}
          onHome={() => { invoke<string>('home').then(h => selectFolders([h])).catch(e => setStatus(String(e))); }} />

        <label>SAVED SEARCHES</label>
        {saved.map((s, i) => (
          <div className="location" key={i}>
            <button onClick={() => { selectFolders(s.roots); setRules(s.rules); setText(s.name); setAdvanced(true); }}>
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
          <strong>{filter ? `${filteredRows.length.toLocaleString()} of ` : ''}{rows.length.toLocaleString()} results</strong>
          <input className="result-filter" aria-label="Filter results" placeholder="Filter results…" value={filter} onChange={e => { setFilter(e.target.value); setSelected(null); }} />
          <span />
          <button aria-label="Compact rows" title="Compact rows" aria-pressed={compact} onClick={() => { setCompact(!compact); persist('myfind-compact', !compact); }}><List /></button>
          <button aria-label="Show details" title="Show details" aria-pressed={showDetails} onClick={() => setShowDetails(!showDetails)}><PanelRight /></button>
          <button onClick={saveSearch}><Bookmark /> Save search</button>
          <button disabled={!rows.length} onClick={exportResults}><Download /> Export</button>
        </div>

        <div className="results">
          <ResultsList
            rows={filteredRows} sort={sort} ascending={ascending} setSort={setSort} setAscending={setAscending}
            selected={selected} setSelected={setSelected} busy={busy}
            actions={actions} compact={compact} searchId={jobRef.current + filter}
          />

          {selected && showDetails && <FileDetails file={selected} onClose={() => setSelected(null)} actions={actions} />}
        </div>

        <footer role="status">{status}</footer>
      </main>
    </div>
  );
}

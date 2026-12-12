import React, { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { Bookmark, Download, List, PanelRight, Plus, Search, ShieldCheck, X } from 'lucide-react';
import appIcon from '../../src-tauri/icons/128x128.png';
import { DocumentSettings } from './DocumentSettings';
import { SearchBar } from './SearchBar';
import { RuleEditor } from './RuleEditor';
import { ResultsList } from './ResultsList';
import { FileDetails } from './FileDetails';
import { FolderLocations, SidebarGroup } from './FolderLocations';
import { FileActions, FileRow as Row } from './ResultActions';
import { EmptyResults, SaveSearchDialog, SearchPhase } from './SearchTools';
import { useSearchDraft } from './useSearchDraft';
import { CustomFilters, FilterDialog, FilterDialogState } from './CustomFilters';
import { isContentField, type CustomFilter } from '../filterRules';
import { readFolders, uniqueFolders, pathKey, containingFolder, FOLDER_LIMIT } from '../locations.mjs';
import { emptyView, exportRows, updateView } from '../resultView';
import { APPEARANCE_KEY, Appearance, displayAppearance, readAppearance } from '../appearance';
import { AppearanceDialog } from './AppearanceDialog';

type PendingResults = {
  rows: Row[];
  published: boolean;
  scanned: number;
  source: string;
  timer?: ReturnType<typeof setTimeout>;
};
const PUBLISH_INTERVAL = 100;

export function AppLayout({ onTheme }: { onTheme?: (theme: Appearance['theme']) => void }) {
  const [roots, setRoots] = useState<string[]>(() => readFolders('myfind-roots', Infinity));
  const [favorites, setFavorites] = useState<string[]>(() => readFolders('myfind-favorites'));
  const [recent, setRecent] = useState<string[]>(() => readFolders('myfind-recent'));
  const [view, dispatch] = React.useReducer(updateView, emptyView);
  const { rows, visible: filteredRows, filter, sort, ascending } = view;
  const [appearance, setAppearance] = useState(readAppearance);
  const [showDetails, setShowDetails] = useState(true);
  const [sidebar, setSidebar] = useState(() => localStorage.getItem('myfind-sidebar') !== 'false');
  const [dialog, setDialog] = useState<'search' | 'documents' | FilterDialogState | { type: 'appearance'; value: Appearance } | null>(null);
  const preview = dialog && dialog !== 'search' && dialog !== 'documents' && dialog.type === 'appearance' ? dialog.value : null;
  const display = preview ?? appearance;
  const compact = display.density === 'compact';
  React.useLayoutEffect(() => displayAppearance(display), [display]);
  useEffect(() => onTheme?.(display.theme), [onTheme, display.theme]);
  const [phase, setPhase] = useState<SearchPhase>('idle');
  const [lastQuery, setLastQuery] = useState('');
  const [error, setError] = useState('');
  const busy = phase === 'running';
  const [selected, setSelected] = useState<Row | null>(null);
  const [status, setStatus] = useState('Ready to search');
  const [ready, setReady] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const focusFirst = useRef<() => void>(null);
  const pending = useRef<PendingResults | null>(null);
  const jobRef = useRef('');
  const jobRefOptions = useRef({ mode: '', result_limit: 50000, calculate_folder_sizes: false });
  const persist = React.useCallback((key: string, value: unknown) => {
    try { localStorage.setItem(key, JSON.stringify(value)); }
    catch { setStatus('Your changes work for this session, but could not be saved.'); }
  }, []);
  const draft = useSearchDraft(roots, persist, setStatus);
  function saveAppearance(next: Appearance) {
    setAppearance(next);
    persist(APPEARANCE_KEY, next);
    // Keep older versions' quick toggle in sync for downgrades.
    persist('myfind-compact', next.density === 'compact');
    setDialog(null);
  }
  const { advanced, setAdvanced } = draft;
  const [indexFolders, setIndexFolders] = useState<string[]>(() => readFolders('tapp-index-folders', Infinity));
  const [watching, setWatching] = useState<string[]>(() => readFolders('tapp-watch-folders', Infinity).filter((p: string) => indexFolders.includes(p)));
  const [ocrLanguage, setOcrLanguage] = useState('');
  const indexed = roots.length > 0 && roots.every(p => indexFolders.includes(p));
  const contentOptions = draft.contentSearch ? {
    ...(indexed && { local_index: true }), ...(ocrLanguage && { ocr_language: ocrLanguage }),
  } : {};
  const query = { ...draft.query, ...contentOptions };
  function changeIndex(folders: string[]) {
    setIndexFolders(folders);
    persist('tapp-index-folders', folders);
  }
  function rememberWatches(next: string[]) {
    setWatching(next);
    persist('tapp-watch-folders', next);
  }
  const manage = (watch: string[], refresh: string[] = [], forget: string[] = []) =>
    invoke<void>('manage_index', { watch, refresh, forget });
  useEffect(() => {
    if (watching.length) manage(watching).catch(e => setStatus(String(e)));
  }, []);
  const fingerprint = JSON.stringify(query);
  const dirty = !!lastQuery && lastQuery !== fingerprint;

  const discardPending = React.useCallback(() => {
    clearTimeout(pending.current?.timer);
    pending.current = null;
  }, []);

  // Initialize: set home directory as default root
  useEffect(() => {
    invoke<string>('home').then(h => setRoots(current => current.length ? current : h ? [h] : []))
      .catch(e => setStatus(String(e)));

    let dispose: (() => void) | undefined;
    let active = true;

    function publish(batch: PendingResults, finished = false) {
      if (!active || pending.current !== batch) return;
      clearTimeout(batch.timer);
      batch.timer = undefined;
      if (batch.rows.length) {
        dispatch({ type: 'append', rows: batch.rows });
        batch.rows = [];
        batch.published = true;
      }
      if (!finished) setStatus(`${batch.scanned.toLocaleString()} entries checked · ${batch.source}`);
    }

    listen<any>('search-update', ({ payload }) => {
      const batch = pending.current;
      if (!active || !batch || payload.id !== jobRef.current) return;
      const e = payload.event;

      if (e.type === 'batch') {
        batch.rows.push(...e.rows);
        batch.scanned = e.scanned;
        batch.source = e.source;
        // Show the first matches immediately. Combine subsequent bursts into
        // one update per interval, including progress-only events.
        if (!batch.published && batch.rows.length) publish(batch);
        else batch.timer ??= setTimeout(() => publish(batch), PUBLISH_INTERVAL);
      } else if (e.type === 'done') {
        publish(batch, true);
        pending.current = null;
        setPhase(e.cancelled ? 'stopped' : 'finished');
        setStatus(
          `${e.cancelled ? 'Stopped' : 'Finished'} · ${e.count.toLocaleString()} ${e.count === 1 ? 'match' : 'matches'} · ${e.seconds.toFixed(1)}s` +
          (e.reused ? ' · ' + e.reused.toLocaleString() + ' reused' : '') +
          (e.skipped ? ` · ${e.skipped} inaccessible ${e.skipped === 1 ? 'entry' : 'entries'}` : '') +
          (e.limited ? ' · ' + jobRefOptions.current.result_limit.toLocaleString() + ' result limit reached' : '') +
          (e.warnings.length ? ' · ' + e.warnings.join(' ') : '') +
          (jobRefOptions.current.mode === 'fast' ? ' · Indexed coverage only' : '')
        );
      }
    }).then(f => { if (active) { dispose = f; setReady(true); } else f(); })
      .catch(e => setStatus(String(e)));

    return () => { active = false; jobRef.current = ''; discardPending(); dispose?.(); };
  }, [discardPending]);

  const stopSearch = async () => {
    try { await invoke('cancel'); } catch (e) { setStatus(String(e)); }
  };

  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (dialog || event.defaultPrevented || event.isComposing) return;
      if ((event.metaKey || event.ctrlKey) && event.key === ',') {
        event.preventDefault();
        setDialog({ type: 'appearance', value: appearance });
      } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        inputRef.current?.focus();
        inputRef.current?.select();
      } else if (event.key === 'Escape' && busy) {
        event.preventDefault();
        stopSearch();
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [busy, dialog, appearance]);

  function clearResults(relevance = false) {
    discardPending();
    dispatch({ type: 'clear', relevance });
    setSelected(null);
    setError('');
  }

  function clearCriteria() {
    draft.clear();
    inputRef.current?.focus();
  }

  function newSearch() {
    if (busy) return;
    jobRef.current = '';
    setLastQuery('');
    setPhase('idle');
    setStatus('Ready to search');
    clearCriteria();
    clearResults();
  }

  function addPreset(id: string, toggle = false) {
    draft.addPreset(id, toggle);
    inputRef.current?.focus();
  }

  function checkCriteria(asFilter = false) {
    if (asFilter && !query.rules.length) return false;
    if (!asFilter && !roots.length) { setStatus('Choose at least one search folder.'); return false; }
    if (!asFilter && draft.scope !== 'name' && !query.rules.some(rule => isContentField(rule.field))) {
      setStatus('Enter text to find in documents or switch the search scope to Name.');
      inputRef.current?.focus();
      return false;
    }
    const missing = query.rules.findIndex(r => {
      if (isContentField(r.field) && !r.value.trim()) return true;
      if (r.op === 'within') return !r.value;
      if (['contains_any', 'equals_any', 'starts_any', 'ends_any'].includes(r.op)) return !r.value.split(',').some(item => item.trim());
      if (['words', 'contains_all'].includes(r.op)) return !r.value.trim();
      if (asFilter && !r.value && r.op !== 'equals') return true;
      if (['modified', 'created', 'accessed', 'size'].includes(r.field)) {
        return !r.value || !Number.isFinite(Number(r.value)) || (r.field === 'size' && Number(r.value) < 0);
      }
      return false;
    });
    if (missing < 0) return true;
    setAdvanced(true);
    setStatus('Enter a value for rule ' + (missing + 1) + ' or remove it.');
    queueMicrotask(() => document.querySelectorAll('.rule')[missing]?.querySelector<HTMLInputElement>('.rule-value input')?.focus());
    return false;
  }

  function saveFilter() {
    if (checkCriteria(true)) setDialog({ type: 'save' });
  }

  function applyFilter(item: CustomFilter, add: boolean) {
    draft.applyFilter(item, add);
    setDialog(null);
    // Wait for the modal to release focus before preparing for Enter.
    queueMicrotask(() => inputRef.current?.focus());
  }

  function chooseFilter(item: CustomFilter) {
    if (draft.hasCriteria) setDialog({ type: 'apply', filter: item });
    else applyFilter(item, false);
  }

  const startSearch = async () => {
    if (busy || pending.current || !ready || !checkCriteria()) return;
    const request = { ...draft.forRun(), ...contentOptions };
    clearResults(request.rules.some(r => r.op === 'semantic'));
    setLastQuery(JSON.stringify(request));
    setPhase('running');
    jobRefOptions.current = request;
    const id = crypto.randomUUID();
    jobRef.current = id;
    pending.current = { rows: [], published: false, scanned: 0, source: '' };
    setStatus('Starting search…');

    try {
      await invoke('search', { id, query: request });
      if (jobRef.current === id) rememberFolders(roots);
    } catch (e) {
      if (jobRef.current !== id || !pending.current) return;
      clearResults();
      setError(String(e));
      setStatus(String(e));
      setPhase('failed');
    }
  };

  const rememberFolders = React.useCallback((paths: string[]) => {
    const next = uniqueFolders([...paths, ...recent], FOLDER_LIMIT);
    setRecent(next); persist('myfind-recent', next);
  }, [recent, persist]);
  const selectFolders = React.useCallback((paths: string[]) => {
    const next = uniqueFolders(paths);
    if (!next.length) return;
    setRoots(next); persist('myfind-roots', next);
    rememberFolders(next);
    inputRef.current?.focus();
  }, [persist, rememberFolders]);
  const pickFolders = async (append = false) => {
    try {
      const paths = await open({ directory: true, multiple: true, defaultPath: roots[0], title: 'Choose search folders' });
      if (paths) selectFolders([...(append ? roots : []), ...(Array.isArray(paths) ? paths : [paths])]);
    } catch (e) { setStatus(String(e)); }
  };
  const chooseLocation = () => pickFolders();
  const addLocation = () => pickFolders(true);
  const toggleFavorite = React.useCallback((path: string) => {
    const exists = favorites.some(p => pathKey(p) === pathKey(path));
    if (!exists && favorites.length >= FOLDER_LIMIT) { setStatus('You can keep up to 10 favorite folders. Remove one to add another.'); return; }
    const next = exists ? favorites.filter(p => pathKey(p) !== pathKey(path)) : [...favorites, path];
    setFavorites(next); persist('myfind-favorites', next);
  }, [favorites, persist]);
  const addFavorite = async () => {
    try {
      const path = await open({ directory: true, multiple: false, defaultPath: roots[0], title: 'Add a favorite folder' });
      if (typeof path === 'string' && !favorites.some(p => pathKey(p) === pathKey(path))) toggleFavorite(path);
    } catch (e) { setStatus(String(e)); }
  };

  const exportResults = async () => {
    try {
      const p = await save({ defaultPath: 'tapp-find-results.csv', filters: [{ name: 'CSV', extensions: ['csv'] }] });
      if (p) { await invoke('export_csv', { path: p, rows: exportRows(view) }); setStatus('Results exported'); }
    } catch (e) { setStatus(String(e)); }
  };

  const actions = React.useMemo<FileActions>(() => ({
    onOpen: async path => { try { await invoke('open_item', { path }); } catch (e) { setStatus(String(e)); } },
    onReveal: async path => { try { await revealItemInDir(path); } catch (e) { setStatus(String(e)); } },
    onCopy: async text => { try { await navigator.clipboard.writeText(text); setStatus('Copied to clipboard'); } catch (e) { setStatus(String(e)); } },
    onUseFolder: file => { selectFolders([file.kind === 'folder' ? file.path : containingFolder(file.path)]); inputRef.current?.focus(); },
    onFavoriteFolder: file => {
      const path = file.kind === 'folder' ? file.path : containingFolder(file.path);
      if (favorites.some(p => pathKey(p) === pathKey(path))) setStatus('This folder is already a favorite.');
      else toggleFavorite(path);
    },
    onRemove: file => { dispatch({ type: 'remove', path: file.path }); setSelected(null); },
    revealLabel: /Mac/.test(navigator.platform) ? 'Reveal in Finder' : /Win/.test(navigator.platform) ? 'Show in Explorer' : 'Reveal in folder',
  }), [favorites, selectFolders, toggleFavorite]);

  const sortBy = React.useCallback((field: string) => dispatch({ type: 'sort', field }), []);
  const setFilter = (text: string) => { dispatch({ type: 'filter', text }); setSelected(null); };
  const clearFilter = () => setFilter('');
  const focusResults = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== 'ArrowDown' || event.nativeEvent.isComposing || !filteredRows.length ||
        event.shiftKey || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    focusFirst.current?.();
  };
  const shortcut = /Mac/.test(navigator.platform) ? '⌘ F' : 'Ctrl F';

  return (
    <div className={'app' + (compact ? ' compact' : '')}>
      <aside id="sidebar" hidden={!sidebar}>
        <div className="brand">
          <img src={appIcon} alt="Searching calico cat" />
          <div>
            <div className="brand-name">Tapp Find</div>
            <div className="brand-subtitle">File &amp; Content Search</div>
          </div>
        </div>
        <button className="new-search" onClick={newSearch} disabled={busy} title="Start over in the same folders">
          <Plus />New search
        </button>
        <FolderLocations roots={roots} favorites={favorites} recent={recent}
          onChoose={chooseLocation} onAdd={addLocation} onAddFavorite={addFavorite}
          onSelect={selectFolders} onFavorite={toggleFavorite}
          onClearRecent={() => { setRecent([]); persist('myfind-recent', []); }}
          onHome={() => { invoke<string>('home').then(h => selectFolders([h])).catch(e => setStatus(String(e))); }}>
          <CustomFilters filters={draft.filters} onApply={chooseFilter}
            onRemove={filter => setDialog({ type: 'delete', filter })} />
          {!!draft.saved.length && <SidebarGroup name="Saved searches">
            {draft.saved.map((search, index) => (
              <div className="location shortcut" key={index}>
                <button title={search.roots.join('\n')} onClick={() => {
                  selectFolders(search.roots);
                  draft.restore(search);
                }}>
                  <Bookmark /><span>{search.name}</span>
                </button>
                <button className="icon-only hover-action" aria-label={'Remove saved search ' + search.name}
                  title="Remove saved search" onClick={() => draft.remove(index)}><X /></button>
              </div>
            ))}
          </SidebarGroup>}
        </FolderLocations>

        <div className="local" title="Your files stay on your device"><ShieldCheck />Local search only</div>
      </aside>

      <main>
        <SearchBar
          onDocuments={() => setDialog('documents')} indexed={indexed} ocr={!!ocrLanguage}
          onAppearance={() => setDialog({ type: 'appearance', value: appearance })}
          text={draft.text} setText={draft.setText} inputRef={inputRef} onFocusResults={focusResults}
          scope={draft.scope} setScope={draft.setScope} contentSearch={draft.contentSearch}
          mode={draft.mode} setMode={draft.setMode} language={draft.language} setLanguage={draft.setLanguage}
          ready={ready} busy={busy} onStart={startSearch} onStop={stopSearch}
          onChooseLocation={chooseLocation} roots={roots}
          favorites={favorites} recent={recent} onSelect={selectFolders} folderSizes={draft.editor.folderSizes}
          languages={draft.languages} onImportPack={draft.importPack}
          advanced={advanced} ruleCount={query.rules.length} onToggleRules={() => setAdvanced(!advanced)}
          hasCriteria={draft.hasCriteria} onClear={clearCriteria} onPreset={addPreset}
          onSave={() => { if (checkCriteria()) setDialog('search'); }}
          filters={draft.filters} onApplyFilter={chooseFilter} onSaveFilter={saveFilter}
          sidebar={sidebar} onToggleSidebar={() => { setSidebar(!sidebar); persist('myfind-sidebar', !sidebar); }}
        >
          <RuleEditor {...draft.editor} onSaveFilter={saveFilter} />
          {!advanced && !!draft.modifiers.length &&
            <button className="modifiers" onClick={() => setAdvanced(true)}>{draft.modifiers.join(' · ')}</button>}
        </SearchBar>

        {dirty && (!!rows.length || busy) && <div className="pending" role="note">
          {busy ? 'Searching with the previous criteria' : 'Showing previous results'}
          {!busy && <button onClick={startSearch}>Update results</button>}
        </div>}

        {!!rows.length && <div className="resultsbar">
          <strong>{filter ? filteredRows.length.toLocaleString() + ' of ' : ''}{rows.length.toLocaleString()} {rows.length === 1 ? 'result' : 'results'}</strong>
          <div className="result-filter">
            <Search />
            <input aria-label="Filter results" title="Filter the displayed file names and paths" placeholder="Filter results…" value={filter}
              onChange={e => setFilter(e.target.value)}
              onKeyDown={e => {
                if (e.key === 'Escape' && filter) { e.stopPropagation(); clearFilter(); }
                else focusResults(e);
              }} />
            {filter && <button className="icon-only" aria-label="Clear result filter" onClick={clearFilter}><X /></button>}
          </div>
          <span className="spacer" />
          <button className="icon-only" aria-label="Compact rows" title="Compact rows" aria-pressed={compact}
            onClick={() => saveAppearance({ ...appearance, density: compact ? 'comfortable' : 'compact' })}><List /></button>
          <button className="icon-only" aria-label="Show details" title="Show details" aria-pressed={showDetails}
            onClick={() => setShowDetails(!showDetails)}><PanelRight /></button>
          <button disabled={!filteredRows.length} onClick={exportResults} aria-label="Export" title="Export visible results as CSV">
            <Download />{display.toolbar === 'labels' && 'Export'}
          </button>
        </div>}

        <div className="results">
          <ResultsList rows={filteredRows} sort={sort} ascending={ascending} sortBy={sortBy}
            textSize={display.text}
            folderSizes={jobRefOptions.current.calculate_folder_sizes}
            selected={selected} setSelected={setSelected} busy={busy} actions={actions} compact={compact}
            focusFirst={focusFirst} searchId={jobRef.current + filter}
            emptyState={filteredRows.length ? null : <EmptyResults phase={phase} filtered={!!filter && !!rows.length} dirty={dirty}
              documents={draft.scope === 'content' || draft.scope === 'meaning'} meaning={draft.scope === 'meaning'} hasRules={draft.hasCriteria} error={error} onClearFilter={clearFilter} onEdit={() => setAdvanced(true)}
              onPreset={id => addPreset(id, true)} isApplied={id => draft.presetIndex(id) >= 0}
              onStart={startSearch} onChoose={chooseLocation} canRun={ready} />}
          />
          {selected && showDetails && <FileDetails file={selected} onClose={() => setSelected(null)} actions={actions}
            folderSizes={jobRefOptions.current.calculate_folder_sizes} />}
        </div>

        <footer role="status">
          <span title={status}>{status}</span>
          <span className="key-hint">{busy ? 'Stop' : 'Focus search'}<kbd>{busy ? 'Esc' : shortcut}</kbd></span>
        </footer>
      </main>

      {dialog === 'documents' && <DocumentSettings roots={roots} indexed={indexed} language={ocrLanguage}
        folders={indexFolders} watching={watching}
        onClear={() => { changeIndex([]); rememberWatches([]); }} onClose={() => setDialog(null)}
        onManage={async (action, path) => {
          const next = action === 'refresh' ? watching : watching.filter(p => p !== path);
          await manage(next, action === 'refresh' ? [path] : [], action === 'forget' ? [path] : []);
          rememberWatches(next);
          if (action === 'forget') changeIndex(indexFolders.filter(p => p !== path));
        }}
        onApply={async (index, auto, lang) => {
          const next = index && auto ? Array.from(new Set([...watching, ...roots])) : watching.filter(p => !roots.includes(p));
          if (next.length !== watching.length) {
            await manage(next);
            rememberWatches(next);
          }
          if (index !== indexed) changeIndex(index ? Array.from(new Set([...indexFolders, ...roots])) : indexFolders.filter(p => !roots.includes(p)));
          setOcrLanguage(lang);
          setDialog(null);
          inputRef.current?.focus();
        }} />}
      {dialog === 'search' && <SaveSearchDialog
        initialName={draft.text.trim().slice(0, 100) || 'Search ' + (draft.saved.length + 1)}
        scope={roots.join(' · ')} onClose={() => setDialog(null)}
        onSave={name => { draft.save(name); setDialog(null); inputRef.current?.focus(); }} />}
      {preview && <AppearanceDialog value={preview} onChange={value => setDialog({ type: 'appearance', value })}
        onApply={() => saveAppearance(preview)} onClose={() => setDialog(null)} />}
      {dialog && dialog !== 'search' && dialog !== 'documents' && dialog.type !== 'appearance' && <FilterDialog state={dialog}
        current={draft.currentFilter} filters={draft.filters} onClose={() => setDialog(null)}
        onSave={name => { draft.saveFilter(name); setDialog(null); }}
        onApply={applyFilter} onDelete={item => { draft.deleteFilter(item); setDialog(null); }} />}
    </div>
  );
}

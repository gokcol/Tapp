import React, { useState, useEffect, useRef } from 'react';
import { Channel, invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { ArrowLeft, BookOpenText, Check, ListFilter, Download, List, PanelRight, Plus, Search, ShieldCheck, X } from 'lucide-react';
import { Brand, SavedItems, WorkspaceBar } from './WorkspaceBar';
import { indexHealth, IndexHealth, LiveStatistics, SearchStatistics, type Metrics } from './PerformanceStatus';
import { CACHE_KEY, cacheOverlaps, localIndexCovers, readDocumentCache, sameCache, type DocumentCache } from '../documentCache';
import { DocumentSettings } from './DocumentSettings';
import { SearchBar } from './SearchBar';
import { RuleEditor } from './RuleEditor';
import { RankingPreview, ResultsList } from './ResultsList';
import { Explore } from './Explore';
import { WithinResults } from './WithinResults';
import { FileDetails } from './FileDetails';
import { FolderLocations, type FolderControls } from './FolderLocations';
import { FileActions, FileRow as Row, type MatchPreview } from './ResultActions';
import { DeleteSavedDialog, EmptyResults, SaveSearchDialog, SearchPhase, type Rule } from './SearchTools';
import { useSearchDraft } from './useSearchDraft';
import { emptyHistory, rememberSearch, type HistoryControls, type Visit } from './searchHistory';
import { CustomFilters, FilterDialog, FilterDialogState } from './CustomFilters';
import { parseSmart } from '../smartQuery.mjs';
import { isContentField, searchRules, type CustomFilter } from '../filterRules';
import { readFolders, uniqueFolders, pathKey, containingFolder, FOLDER_LIMIT } from '../locations.mjs';
import { emptyView, exportRows, updateView } from '../resultView';
import { APPEARANCE_KEY, Appearance, displayAppearance, readAppearance } from '../appearance';
import { PERFORMANCE_KEY, currentPreset, exclusionsChanged, readPerformance, resourceOptions } from '../performance';
import { UpdatesDialog } from './UpdatesDialog';
import { type UpdatePage, useAppUpdates } from './useAppUpdates';
import { AppearanceDialog } from './AppearanceDialog';

type SearchEvent =
  | { type: 'batch'; rows: Row[]; provisional?: Row[]; scanned: number; source: string }
  | { type: 'done'; count: number; scanned: number; cancelled: boolean; seconds: number;
      limited: boolean; reused: number; skipped: number; warnings: string[] };

type PendingResults = {
  visit?: Visit;
  rows: Row[];
  published: number;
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
  const { sorted: rows, filter, sort, ascending } = view;
  const [ranking, setRanking] = useState<Row[]>([]);
  const [performance, setPerformance] = useState(readPerformance);
  const [appearance, setAppearance] = useState(readAppearance);
  const [showDetails, setShowDetails] = useState(true);
  const [showSidebar, setShowSidebar] = useState(() => localStorage.getItem('myfind-sidebar') === 'true');
  const [dialog, setDialog] = useState<UpdatePage | 'search' | 'documents' | 'within' | 'explore' | FilterDialogState |
    { type: 'delete-search'; index: number } | { type: 'appearance'; value: Appearance; sidebar: boolean } | null>(null);
  const updatePage = dialog === 'updates' || dialog === 'whats-new' || dialog === 'about' || dialog === 'help' ? dialog : null;
  const openSettings = () => setDialog({ type: 'appearance', value: appearance, sidebar: showSidebar });
  const updates = useAppUpdates(updatePage ?? (dialog ? 'blocked' : null), setDialog, openSettings);
  const preview = dialog && typeof dialog === 'object' && dialog.type === 'appearance' ? dialog : null;
  const display = preview?.value ?? appearance;
  const sidebar = preview?.sidebar ?? showSidebar;
  const compact = display.density === 'compact';
  React.useLayoutEffect(() => displayAppearance(display), [display]);
  useEffect(() => onTheme?.(display.theme), [onTheme, display.theme]);
  const [phase, setPhase] = useState<SearchPhase>('idle');
  const [lastQuery, setLastQuery] = useState('');
  const [error, setError] = useState('');
  const busy = phase === 'running';
  const [selected, setSelected] = useState<Row | null>(null);
  const [metrics, setMetrics] = useState<Metrics>();
  const [status, setStatus] = useState('Ready to search');
  const [ready, setReady] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const focusFirst = useRef<() => void>(null);
  const pending = useRef<PendingResults | null>(null);
  const jobRef = useRef('');
  const liveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const [editRevision, recordEdit] = React.useReducer((n: number) => n + 1, 0);
  const typed = useRef<string | null>(null);
  const persist = React.useCallback((key: string, value: unknown) => {
    try { localStorage.setItem(key, JSON.stringify(value)); }
    catch { setStatus('Your changes work for this session, but could not be saved.'); }
  }, []);
  const draft = useSearchDraft(roots, persist, setStatus);
  const [history, setHistory] = useState(emptyHistory);
  const [replay, setReplay] = useState<Visit | null>(null);
  function saveAppearance(next: Appearance) {
    setAppearance(next);
    persist(APPEARANCE_KEY, next);
    // Keep older versions' quick toggle in sync for downgrades.
    persist('myfind-compact', next.density === 'compact');
    setDialog(null);
  }
  const { advanced, setAdvanced } = draft;
  const [cache, setCache] = useState(() => readDocumentCache(readFolders('tapp-index-folders', Infinity)));
  const [indexFolders, setIndexFolders] = useState<string[]>(() =>
    cache.mode === 'folders' ? cache.folders : readFolders('tapp-index-folders', Infinity));
  const [watching, setWatching] = useState<string[]>(() => readFolders('tapp-watch-folders', Infinity).filter((p: string) => indexFolders.includes(p)));
  const cacheActive = cacheOverlaps(cache, roots);
  const [ocrLanguage, setOcrLanguage] = useState('');
  const indexed = localIndexCovers(indexFolders, roots, performance.excluded_paths);
  const canUseLocal = indexed && (!draft.contentSearch || cacheActive);
  const mode = draft.mode === 'local' && !canUseLocal ? 'hybrid' : draft.mode;
  const contentOptions = {
    mode,
    ...(performance.model !== 'auto' && { model: performance.model }),
    ...resourceOptions(performance, indexed || cacheActive ? cache : undefined),
    ...(((draft.contentSearch && cacheActive) || mode === 'local') && { local_index: true }),
    ...(draft.contentSearch && ocrLanguage && { ocr_language: ocrLanguage }),
  };
  const query = { ...draft.query, ...contentOptions };
  const jobRefOptions = useRef({ ...query, live: false });
  // Retain one immutable view for Back. Never retain a chain of previous
  // results or recopy thousands of excerpts into saved searches.
  const [base, setBase] = useState<{
    view: typeof view; options: typeof jobRefOptions.current; phase: SearchPhase;
    status: string; metrics?: Metrics; text: string; count: number; selected: Row | null;
    related: boolean; similar: boolean;
  } | null>(null);
  const filteredRows = React.useMemo(() => base?.similar ? view.visible.filter(r => r.similar_text) : view.visible,
    [base?.similar, view.visible]);
  const similarCount = React.useMemo(() => base?.related ? rows.reduce((n, r) => n + Number(!!r.similar_text), 0) : 0,
    [base?.related, rows]);
  function changeCache(next: DocumentCache) {
    setCache(next);
    persist(CACHE_KEY, next);
  }
  function changeIndex(folders: string[]) {
    setIndexFolders(folders);
    persist('tapp-index-folders', folders);
  }
  function rememberWatches(next: string[]) {
    setWatching(next);
    persist('tapp-watch-folders', next);
  }
  const indexRevision = useRef(0);
  const [restoring, setRestoring] = useState(!!indexFolders.length);
  const manage = (watch: string[], refresh: string[] = [], forget: string[] = [], options = performance, selection = cache, prune = false) => {
    indexRevision.current++;
    return invoke<void>('manage_index', { watch, refresh, forget, ...resourceOptions(options, selection), ...(prune && { pruneCache: true }) });
  };
  useEffect(() => {
    if (!performance.idle) return;
    let last = 0;
    function activity() {
      if (Date.now() - last < 500) return;
      last = Date.now();
      invoke('index_activity').catch(() => {});
    }
    window.addEventListener('keydown', activity);
    window.addEventListener('pointerdown', activity);
    window.addEventListener('wheel', activity);
    return () => {
      window.removeEventListener('keydown', activity);
      window.removeEventListener('pointerdown', activity);
      window.removeEventListener('wheel', activity);
    };
  }, [performance.idle]);
  useEffect(() => {
    if (!indexFolders.length) return;
    let active = true;
    const revision = indexRevision.current;
    // A failed status check must not prevent opt-in watches from starting.
    indexHealth().catch(() => undefined).then(async state => {
      if (!active || revision !== indexRevision.current) return;
      const resume = indexFolders.filter(p => !watching.includes(p) && state?.interrupted?.includes(p));
      if (watching.length || resume.length) await manage(watching, resume);
    }).catch(e => { if (active) setStatus(String(e)); })
      .finally(() => { if (active) setRestoring(false); });
    return () => { active = false; };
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

    setReady(true);
    return () => { jobRef.current = ''; discardPending(); };
  }, [discardPending]);

  // A stable callback keeps old result lists out of the per-job channel.
  const receiveEvent = React.useCallback((id: string, e: SearchEvent) => {
    const batch = pending.current;
    if (!batch || id !== jobRef.current) return;
    function publish(batch: PendingResults, finished = false) {
      if (pending.current !== batch) return;
      clearTimeout(batch.timer);
      batch.timer = undefined;
      if (batch.rows.length) {
        dispatch({ type: 'append', rows: batch.rows });
        batch.published += batch.rows.length;
        batch.rows = [];
      }
      if (!finished) setStatus(`${batch.scanned.toLocaleString()} entries checked · ${batch.source}`);
    }

    if (e.type === 'batch') {
      // Provisional rows are an independent snapshot. They never enter
      // exports, search history or final results (including on Stop).
      if (e.provisional) setRanking(e.provisional);
      batch.rows.push(...e.rows);
      batch.scanned = e.scanned;
      batch.source = e.source;
      // Show the first matches immediately. Combine subsequent bursts into
      // one update per interval, including progress-only events.
      if (!batch.published && batch.rows.length) publish(batch);
      else batch.timer ??= setTimeout(() => publish(batch),
        batch.published >= 25_000 ? 320 : batch.published >= 10_000 ? 200 : PUBLISH_INTERVAL);
    } else if (e.type === 'done') {
      publish(batch, true);
      setRanking([]);
      pending.current = null;
      const visit = batch.visit;
      if (visit && !e.cancelled) setHistory(current => rememberSearch(current, visit));
      setMetrics({ ms: Math.round(e.seconds * 1000), scanned: e.scanned ?? batch.scanned, reused: e.reused ?? 0 });
      setPhase(e.cancelled ? 'stopped' : 'finished');
      setStatus(
        `${e.cancelled ? 'Stopped' : jobRefOptions.current.live ? 'Preview' : 'Finished'} · ${e.count.toLocaleString()} ${e.count === 1 ? 'match' : 'matches'} · ${e.seconds.toFixed(1)}s` +
        (e.reused ? ' · ' + e.reused.toLocaleString() + ' reused' : '') +
        (e.skipped ? ` · ${e.skipped} inaccessible ${e.skipped === 1 ? 'entry' : 'entries'}` : '') +
        (e.limited ? ' · ' + jobRefOptions.current.result_limit.toLocaleString() + ' result limit reached' : '') +
        (e.warnings.length ? ' · ' + e.warnings.join(' ') : '') +
        (jobRefOptions.current.live ? ' · Local preview · Enter for full search' :
          jobRefOptions.current.mode === 'local' ? ' · Local snapshot only' : '') +
        (jobRefOptions.current.mode === 'fast' ? ' · Indexed coverage only' : '')
      );
    }
  }, []);

  const stopSearch = async () => {
    try { await invoke('cancel', { id: jobRef.current }); } catch (e) { setStatus(String(e)); }
  };

  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (dialog || event.defaultPrevented || event.isComposing) return;
      if ((event.metaKey || event.ctrlKey) && event.key === ',') {
        event.preventDefault();
        openSettings();
      } else if (event.key === 'F1' && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
        event.preventDefault();
        setDialog('help');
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
  }, [busy, dialog, appearance, showSidebar]);

  function clearResults(relevance = false) {
    discardPending();
    setRanking([]);
    setMetrics(undefined);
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
    setBase(null);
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
    if (!asFilter && draft.scope !== 'name' && !(draft.scope === 'smart' && query.rules.length) && !query.rules.some(rule => isContentField(rule.field))) {
      setStatus('Enter text to find in documents or switch the search scope to Name.');
      inputRef.current?.focus();
      return false;
    }
    // An empty exact extension is intentional for extensionless items, but
    // cannot match a PDF (or any other exact extension) under Match all.
    const blankExtension = query.rules.findIndex(r => r.field === 'extension' && r.op === 'equals' && !r.value);
    if (!query.any && blankExtension !== -1 &&
        query.rules.some(r => r.field === 'extension' && r.op === 'equals' && r.value)) {
      setAdvanced(true);
      setStatus('Rule ' + (blankExtension + 1) + ' requires no extension. Remove it or change the other extension rule.');
      queueMicrotask(() => document.querySelectorAll('.rule')[blankExtension]?.querySelector<HTMLInputElement>('.rule-value input')?.focus());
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

  const runSearch = async (live: boolean, refine?: Rule, related?: Row) => {
    clearTimeout(liveTimer.current);
    if (((busy || pending.current) && !jobRefOptions.current.live) || !ready) return;
    if (live && (!canUseLocal || !query.rules.length || query.rules.some(r => !r.value.trim()) ||
        query.hidden || query.packages || query.include_trash || query.calculate_folder_sizes)) return;
    const secondary = !!(refine || related);
    if (!live && !secondary && !checkCriteria()) return;
    const full = secondary ? query : { ...draft.forRun(), ...contentOptions };
    let request = live ? { ...full, mode: 'local', local_index: true, result_limit: Math.min(100, full.result_limit) } : full;
    if (secondary) {
      const { live: _live, ...source } = jobRefOptions.current;
      const local = source.mode === 'local';
      if (base || !filteredRows.length || (local && !indexed) || JSON.stringify(source.roots) !== JSON.stringify(roots)) return;
      const now = new Date();
      const rules = refine?.op === 'smart'
        ? searchRules(parseSmart(refine.value, source.language, now, draft.languages).rules, now)
        : refine ? [refine] : [];
      if (refine && !rules.length) return;
      request = {
        ...source, policy: resourceOptions(performance, cache).policy, rules, any: false,
        model: performance.model, calculate_folder_sizes: false, mode: local ? 'local' : 'thorough',
        local_index: local || cacheActive, ocr_language: ocrLanguage, result_limit: related ? source.result_limit : 50000,
      };
      setBase({ view, options: jobRefOptions.current, phase, status, metrics,
        text: related?.name ?? refine!.value, count: filteredRows.length, selected, related: !!related, similar: false });
      setDialog(null);
    } else {
      setBase(null);
      setLastQuery(JSON.stringify(full));
    }
    clearResults(!!related || request.rules.some(r => r.op === 'semantic' || r.op === 'smart'));
    setPhase('running');
    jobRefOptions.current = { ...request, live };
    const id = crypto.randomUUID();
    jobRef.current = id;
    pending.current = { rows: [], published: 0, scanned: 0, source: '' };
    if (!live && !secondary) pending.current.visit = replay ?? { recipe: draft.recipe };
    setStatus('Starting search…');

    try {
      const target = refine ? { within: filteredRows.map(row => row.path) } :
        related ? { related: fileMetadata(related) } : live ? { live_preview: true } : {};
      const results = new Channel<SearchEvent>(receiveEvent.bind(null, id));
      await invoke('search', { id, results, query: { ...request, ...target } });
      if (!live && !secondary && jobRef.current === id) rememberFolders(roots);
    } catch (e) {
      if (jobRef.current !== id || !pending.current) return;
      clearResults();
      setError(String(e));
      setStatus(String(e));
      setPhase('failed');
    }
  };

  const startSearch = () => runSearch(false);
  // Run after the selected folders and editable criteria are restored together.
  // This also applies the current index, OCR and resource preferences.
  React.useLayoutEffect(() => {
    if (!replay) return;
    setReplay(null);
    void startSearch();
  }, [replay]);
  function restoreResults() {
    if (!base || busy) return;
    jobRefOptions.current = base.options;
    dispatch({ type: 'restore', view: base.view });
    setPhase(base.phase);
    setStatus(base.status);
    setMetrics(base.metrics);
    setSelected(base.selected);
    setError('');
    setBase(null);
  }
  function fileMetadata({ previews, match_count, similarity, similar_text, ...metadata }: Row) {
    return metadata;
  }
  const loadMatches = (file: Row, offset: number) => {
    const { live: _live, ...options } = jobRefOptions.current;
    const metadata = fileMetadata(file);
    const canCache = options.mode === 'local' ? localIndexCovers(indexFolders, options.roots, performance.excluded_paths)
      : cacheOverlaps(cache, options.roots);
    if (options.mode === 'local' && !canCache) return Promise.reject('The local index is disabled.');
    return invoke<{ previews: MatchPreview[]; match_count: number; page_hits?: Record<string, number> }>('match_page', {
      query: { ...options, local_index: !!options.local_index && canCache, policy: resourceOptions(performance, cache).policy,
        ...(_live && { live_preview: true }),
        ...(base?.related && base.selected && { related: fileMetadata(base.selected) }) },
      file: metadata, offset,
    });
  };
  const editQuery = (value: string, composing = false) => {
    typed.current = composing ? null : value;
    if (!composing && performance.live) recordEdit();
    clearTimeout(liveTimer.current);
    if (jobRefOptions.current.live) {
      if (pending.current) void stopSearch();
      jobRef.current = '';
      jobRefOptions.current.live = false;
      clearResults();
      setLastQuery('');
      setPhase('idle');
      setStatus('Ready to search');
    }
    draft.setText(value);
  };
  // Only user typing can schedule a preview. Restoring a saved search,
  // changing folders, clicking Search or opening a dialog cancels the timer.
  useEffect(() => {
    if (typed.current !== draft.text) return;
    typed.current = null;
    if (!performance.live || !canUseLocal || busy || dialog || !ready || draft.text.trim().length < 3) return;
    liveTimer.current = setTimeout(() => { void runSearch(true); }, performance.live);
    return () => clearTimeout(liveTimer.current);
  }, [editRevision, draft.text, fingerprint, canUseLocal, performance.live, busy, dialog, ready]);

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
      if (p) { await invoke('export_csv', { path: p, rows: exportRows(base?.similar ? { ...view, groups: [filteredRows], filter: '' } : view) }); setStatus('Results exported'); }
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

  const atSearch = phase === 'finished' && !dirty && !jobRefOptions.current.live;
  const visitAt = (position: number) => history.trail[position] ? { recipe: history.trail[position], position } : undefined;
  const navigation: HistoryControls = {
    recent: history.recent,
    back: visitAt(atSearch ? history.cursor - 1 : history.cursor),
    forward: visitAt(history.cursor + 1),
    disabled: busy || !!base || !ready,
    clear: () => setHistory(emptyHistory),
    rerun: visit => {
      clearTimeout(liveTimer.current);
      typed.current = null;
      selectFolders(visit.recipe.roots);
      draft.restoreRecipe(visit.recipe);
      setReplay(visit);
    },
  };

  const controls: FolderControls = {
    roots, favorites, recent, onChoose: chooseLocation, onAdd: addLocation, onAddFavorite: addFavorite,
    onSelect: selectFolders, onFavorite: toggleFavorite,
    onClearRecent: () => { setRecent([]); persist('myfind-recent', []); },
    onHome: () => { invoke<string>('home').then(h => selectFolders([h])).catch(e => setStatus(String(e))); },
  };
  const library = {
    saved: draft.saved, filters: draft.filters, onApply: chooseFilter,
    onRemove: (index: number) => setDialog({ type: 'delete-search', index }),
    onRestore: (index: number) => {
      const search = draft.saved[index];
      selectFolders(search.roots);
      draft.restore(search);
    },
    onDelete: (filter: CustomFilter) => setDialog({ type: 'delete', filter }),
  };

  return (
    <div className={'app' + (compact ? ' compact' : '')}>
      {sidebar && <aside id="sidebar">
        <Brand />
        <button className="new-search" onClick={newSearch} disabled={busy} title="Start over in the same folders">
          <Plus />New search
        </button>
        <FolderLocations {...controls}><SavedItems library={library} /></FolderLocations>
        <div className="local" title="Your files stay on your device"><ShieldCheck />Local search only</div>
      </aside>}

      <main>
        <SearchBar
          onDocuments={() => setDialog('documents')} indexed={indexed} canUseLocal={canUseLocal} cacheActive={cacheActive} ocr={!!ocrLanguage}
          workspace={<WorkspaceBar updates={updates} sidebar={sidebar} controls={controls} library={library} navigation={navigation} busy={busy} onNew={newSearch}
            onSave={() => { if (checkCriteria()) setDialog('search'); }}
            onAppearance={openSettings} />}
          text={draft.text} setText={editQuery} inputRef={inputRef} onFocusResults={focusResults}
          scope={draft.scope} setScope={draft.setScope} contentSearch={draft.contentSearch}
          mode={mode} setMode={draft.setMode} language={draft.language} setLanguage={draft.setLanguage}
          ready={ready} busy={busy && !jobRefOptions.current.live} onStart={startSearch} onStop={stopSearch}
          folderSizes={draft.editor.folderSizes}
          languages={draft.languages} onImportPack={draft.importPack}
          advanced={advanced} ruleCount={query.rules.length} onToggleRules={() => setAdvanced(!advanced)}
          hasCriteria={draft.hasCriteria} onClear={clearCriteria} onPreset={addPreset}
          filters={draft.filters} onApplyFilter={chooseFilter} onSaveFilter={saveFilter}
        >
          <RuleEditor {...draft.editor} onSaveFilter={saveFilter} />
          {!advanced && !!draft.modifiers.length &&
            <button className="modifiers" onClick={() => setAdvanced(true)}>{draft.modifiers.join(' · ')}</button>}
        </SearchBar>

        {dirty && (!!rows.length || busy) && <div className="pending" role="note">
          {busy ? 'Searching with the previous criteria' : 'Showing previous results'}
          {!busy && <button onClick={startSearch}>Update results</button>}
        </div>}

        {base && <div className="pending refinement">
          <button disabled={busy} onClick={restoreResults}><ArrowLeft />Back to results</button>
          <span title={base.text}>{base.related ? 'Related to' :
            'Within ' + base.count.toLocaleString() + (base.count === 1 ? ' item' : ' items') + ' ·'} “{base.text}”</span>
          {base.related && similarCount > 0 && <button className="similar-only" aria-pressed={base.similar}
            title="Show only results with similar wording" onClick={() => { setSelected(null); setBase({ ...base, similar: !base.similar }); }}>
            {base.similar && <Check />}Similar text ({similarCount.toLocaleString()})
          </button>}
        </div>}

        {!!rows.length && <div className="resultsbar">
          <strong>{filter || base?.similar ? filteredRows.length.toLocaleString() + ' of ' : ''}{rows.length.toLocaleString()} {rows.length === 1 ? 'result' : 'results'}</strong>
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
          {!base && <button className="search-within" aria-label="Search within results" aria-haspopup="dialog"
            title="Search within results" disabled={busy || !filteredRows.length ||
              JSON.stringify(roots) !== JSON.stringify(jobRefOptions.current.roots) ||
              (jobRefOptions.current.mode === 'local' && !indexed)}
            onClick={() => setDialog('within')}><ListFilter />{display.toolbar === 'labels' && <span>Search within</span>}</button>}
          <span className="spacer" />
          <button className="explore-toggle" aria-label="Explore files" aria-haspopup="dialog" title="Summarize, ask, compare or find duplicates"
            disabled={busy || !filteredRows.some(r => r.kind === 'file') ||
              JSON.stringify(roots) !== JSON.stringify(jobRefOptions.current.roots) ||
              (jobRefOptions.current.mode === 'local' && !indexed)}
            onClick={() => setDialog('explore')}><BookOpenText />{display.toolbar === 'labels' && <span>Explore</span>}</button>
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
            emptyState={filteredRows.length ? null : busy && !rows.length && ranking.length
              ? <RankingPreview rows={ranking} /> : <EmptyResults phase={phase} filtered={!!filter && !!rows.length} dirty={dirty}
              smart={draft.scope === 'smart'} documents={draft.scope === 'smart'
                ? !query.rules.length || query.rules.some(rule => isContentField(rule.field))
                : draft.scope === 'content' || draft.scope === 'meaning' || draft.scope === 'expression'}
              meaning={draft.scope === 'meaning'} expression={draft.scope === 'expression'} hasRules={draft.hasCriteria} error={error} onClearFilter={clearFilter} onEdit={() => setAdvanced(true)}
              onPreset={id => addPreset(id, true)} isApplied={id => draft.presetIndex(id) >= 0}
              onStart={startSearch} onChoose={chooseLocation} canRun={ready} />}
          />
          {selected && showDetails && <FileDetails file={selected} loadMatches={busy ? undefined : loadMatches}
            onRelated={busy || base || JSON.stringify(jobRefOptions.current.roots) !== JSON.stringify(roots) ||
              (jobRefOptions.current.mode === 'local' && !indexed) ? undefined : file => runSearch(false, undefined, file)} onClose={() => setSelected(null)} actions={actions}
            folderSizes={jobRefOptions.current.calculate_folder_sizes} />}
        </div>

        {performance.statistics && busy && !jobRefOptions.current.live &&
          <LiveStatistics key={jobRef.current} pending={pending} preset={currentPreset(performance) ?? 'Custom'} />}
        {performance.statistics && metrics && <SearchStatistics metrics={metrics} />}
        <footer role="status">
          <span title={status}>{status}</span>
          {!restoring && <IndexHealth folders={indexFolders} budget={performance.storage_mib}
            suspended={dialog === 'documents' || (busy && (indexed || cacheActive))} onOpen={() => setDialog('documents')} />}
          <span className="key-hint">{busy ? 'Stop' : 'Focus search'}<kbd>{busy ? 'Esc' : shortcut}</kbd></span>
        </footer>
      </main>

      {updatePage && <UpdatesDialog page={updatePage} updates={updates} onClose={() => setDialog(null)} />}
      {dialog === 'explore' && <Explore rows={filteredRows} current={selected} actions={actions}
        query={{ ...jobRefOptions.current, rules: [], local_index: cacheActive || (jobRefOptions.current.mode === 'local' && indexed),
          ocr_language: ocrLanguage, policy: resourceOptions(performance, cache).policy }}
        onClose={() => setDialog(null)} />}
      {dialog === 'within' && <WithinResults count={filteredRows.length}
        local={jobRefOptions.current.mode === 'local'} onClose={() => setDialog(null)} onSearch={term => runSearch(false, term)} />}
      {dialog === 'documents' && <DocumentSettings settings={performance} roots={roots} language={ocrLanguage}
        folders={indexFolders} watching={watching} cache={cache}
        onClear={() => { changeCache({ mode: 'off' }); changeIndex([]); rememberWatches([]); }} onClose={() => setDialog(null)}
        onRefreshAll={() => manage(watching, indexFolders.filter(path => !watching.includes(path)))}
        onManage={async (action, path) => {
          const update = action === 'refresh' || action === 'rebuild';
          const next = update ? watching : watching.filter(p => p !== path);
          let selection = cache;
          if (action === 'forget' && cache.mode === 'folders' && cache.folders.includes(path)) {
            const remaining = cache.folders.filter(p => p !== path);
            selection = remaining.length ? { mode: 'folders', folders: remaining } : { mode: 'off' };
          }
          await manage(next, update ? [path] : [], action === 'forget' || action === 'rebuild' ? [path] : [], performance, selection);
          rememberWatches(next);
          if (selection !== cache) changeCache(selection);
          if (action === 'forget') changeIndex(indexFolders.filter(p => p !== path));
        }}
        onApply={async (index, auto, lang, options, selection, removeText) => {
          const shared = selection.mode === 'folders';
          const targets = shared ? selection.folders : roots;
          const folders = shared ? targets : index === undefined ? indexFolders : index
            ? uniqueFolders([...indexFolders, ...roots]) : indexFolders.filter(p => !roots.includes(p));
          const next = (auto === undefined ? watching : auto
            ? uniqueFolders([...watching, ...targets]) : watching.filter(p => !targets.includes(p)))
            .filter(p => folders.includes(p));
          const excluded = exclusionsChanged(options, performance);
          const cacheChanged = removeText || !sameCache(selection, cache);
          const prune = cacheChanged || excluded;
          const expanded = options.storage_mib > performance.storage_mib;
          const refresh = folders.filter(p => !next.includes(p) && (expanded || excluded || !indexFolders.includes(p) || (cacheChanged && cacheOverlaps(selection, [p]))));
          const policyChanged = JSON.stringify(resourceOptions(options)) !== JSON.stringify(resourceOptions(performance));
          if (prune || refresh.length || JSON.stringify(next) !== JSON.stringify(watching) || (next.length && policyChanged)) {
            try {
              await manage(next, refresh, [], options, selection, prune);
            } catch (e) {
              // A failed cleanup may have stopped the previous background worker.
              if (prune && watching.length) await manage(watching);
              throw e;
            }
            rememberWatches(next);
          }
          // Save the independent choice before adding a filename-only folder
          // so a relaunch never interprets it as a legacy document opt-in.
          changeCache(selection);
          if (folders !== indexFolders) changeIndex(folders);
          if (performance !== options) {
            setPerformance(options);
            persist(PERFORMANCE_KEY, options);
          }
          setOcrLanguage(lang);
          setDialog(null);
          inputRef.current?.focus();
        }} />}
      {dialog === 'search' && <SaveSearchDialog
        initialName={draft.text.trim().slice(0, 100) || 'Search ' + (draft.saved.length + 1)}
        scope={roots.join(' · ')} onClose={() => setDialog(null)}
        onSave={name => { draft.save(name); setDialog(null); inputRef.current?.focus(); }} />}
      {preview && <AppearanceDialog value={preview.value} sidebar={preview.sidebar}
        onChange={(value, sidebar = preview.sidebar) => setDialog({ ...preview, value, sidebar })}
        onApply={() => {
          setShowSidebar(preview.sidebar);
          persist('myfind-sidebar', preview.sidebar);
          saveAppearance(preview.value);
        }} onClose={() => setDialog(null)} />}
      {dialog && typeof dialog === 'object' && dialog.type === 'delete-search' &&
        <DeleteSavedDialog kind="saved search" name={draft.saved[dialog.index].name} onClose={() => setDialog(null)}
          onDelete={() => { draft.remove(dialog.index); setDialog(null); }} />}
      {dialog && typeof dialog === 'object' && dialog.type !== 'appearance' && dialog.type !== 'delete-search' && <FilterDialog state={dialog}
        current={draft.currentFilter} filters={draft.filters} onClose={() => setDialog(null)}
        onSave={name => { draft.saveFilter(name); setDialog(null); }}
        onApply={applyFilter} onDelete={item => { draft.deleteFilter(item); setDialog(null); }} />}
    </div>
  );
}

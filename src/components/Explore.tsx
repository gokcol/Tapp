import React, { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { ArrowLeftRight, BookOpenText, ChevronLeft, ChevronRight, Files, GitCompareArrows, MessageCircleQuestion, ShieldCheck } from 'lucide-react';
import { containingFolder } from '../locations.mjs';
import { SearchDialog } from './SearchTools';
import { FileIcon, type FileActions, type FileRow } from './ResultActions';
import { DiscoveryResults, type Report } from './DiscoveryResults';

const tools = {
  summary: { name: 'Summary', icon: BookOpenText, action: 'Summarize', limit: 12,
    hint: 'Get key passages, dates, organizations and keywords from up to 12 documents.' },
  ask: { name: 'Ask', icon: MessageCircleQuestion, action: 'Ask', limit: 12,
    hint: 'Ask about up to 12 documents. Use words from the source to find passages that answer your question.' },
  compare: { name: 'Compare', icon: GitCompareArrows, action: 'Compare files', limit: 2,
    hint: 'Compare two versions in order. Long passages are shortened.' },
  duplicates: { name: 'Duplicates', icon: Files, action: 'Find duplicates', limit: 256,
    hint: 'Check for exact copies and similar text in up to 256 files. Similarity is an estimate.' },
  exact: { name: 'Duplicates', icon: Files, action: 'Find exact copies', limit: 50000,
    hint: 'Check up to 50,000 files of any format by size and SHA-256.' },
};
export type Operation = keyof typeof tools;
const tabs = ['summary', 'ask', 'compare', 'duplicates'] as const;
const pageSize = 50;

function Selection({ files, selection, limit, disabled, update }: {
  files: FileRow[]; selection: Set<FileRow>; limit: number; disabled: boolean;
  update: (rows: Set<FileRow>) => void;
}) {
  const [term, setTerm] = useState('');
  const [page, setPage] = useState(0);
  const filtered = useMemo(() => {
    const word = term.trim().toLowerCase();
    return word ? files.filter(f => f.path.toLowerCase().includes(word) || f.name.toLowerCase().includes(word)) : files;
  }, [files, term]);
  const first = page * pageSize;
  const last = Math.min(first + pageSize, filtered.length);
  const pages = Math.ceil(filtered.length / pageSize);
  const canSelect = filtered.length && filtered.length <= limit;
  return <div className="explore-select">
    <div className="explore-row"><strong>Files</strong><span className="spacer" />
      <span aria-live="polite">{selection.size.toLocaleString()} selected</span></div>
    <input type="search" aria-label="Filter files to explore" placeholder="Filter by name or path" value={term}
      onChange={e => { setPage(0); setTerm(e.target.value); }} />
    <div className="explore-row select-actions">
      <button disabled={disabled || !filtered.length} onClick={() => update(new Set(filtered.slice(0, limit)))}
        title={term ? 'Replace selection with matching files' : undefined}>
        {canSelect ? 'Select all (' + filtered.length.toLocaleString() + ')' : 'Select first ' + limit}</button>
      <span className="spacer" />
      <button disabled={disabled || !selection.size} onClick={() => update(new Set())}>Clear</button>
    </div>
    <div key={page + ':' + term} className="explore-files">
      {filtered.slice(first, last).map(file => <label key={file.path} title={file.path}>
        <input type="checkbox" aria-label={'Select ' + file.name} checked={selection.has(file)}
          disabled={disabled || (!selection.has(file) && selection.size >= limit)}
          onChange={e => {
            const next = new Set(selection);
            if (e.target.checked) next.add(file);
            else next.delete(file);
            update(next);
          }} />
        <FileIcon file={file} />
        <span className="file-label"><b>{file.name}</b><small><bdi>{containingFolder(file.path)}</bdi></small></span>
      </label>)}
      {!filtered.length && <p>No files match this filter.</p>}
    </div>
    {pages > 1 && <div className="explore-row page-nav">
      <button aria-label="Previous files" disabled={!page} onClick={() => setPage(page - 1)}><ChevronLeft /></button>
      <span>{first + 1}–{last} of {filtered.length.toLocaleString()}</span>
      <button aria-label="Next files" disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}><ChevronRight /></button>
    </div>}
  </div>;
}

export function Explore({ rows, current, query, actions, onClose }: {
  rows: FileRow[]; current: FileRow | null; query: { mode: string; [key: string]: unknown };
  actions: FileActions; onClose: () => void;
}) {
  // Snapshot only references to visible files. Keep the chosen result first,
  // even when it was far down a virtualized list.
  const [files] = useState(() => {
    const list = rows.filter(f => f.kind === 'file');
    const index = current ? list.findIndex(f => f.path === current.path) : -1;
    if (index > 0) list.unshift(list.splice(index, 1)[0]);
    return list;
  });
  const [selection, setSelection] = useState(() => new Set(files.slice(0, 1)));
  const [op, setOp] = useState<Operation>('summary');
  const [question, setQuestion] = useState('');
  const [report, setReport] = useState<Report | null>(null);
  const [error, setError] = useState('');
  const [progress, setProgress] = useState<number | null>(null);
  const request = useRef('');
  const pending = progress !== null;
  const dup = op === 'duplicates' || op === 'exact';
  const { limit, hint, action } = tools[op];
  const selected = useMemo(() => Array.from(selection), [selection]);
  const valid = selection.size >= (dup || op === 'compare' ? 2 : 1) && selection.size <= limit;
  useEffect(() => {
    const subscription = listen<[string, number, number]>('discovery-progress', ({ payload: [id, done] }) => {
      if (id === request.current) setProgress(done);
    });
    return () => {
      void subscription.then(stop => stop());
      if (request.current) void invoke('cancel', { id: request.current });
      request.current = '';
    };
  }, []);

  function reset() { setReport(null); setError(''); }
  function choose(next: Set<FileRow>) { reset(); setSelection(next); }
  function switchTool(next: Operation) {
    if (next === op) return;
    reset();
    setOp(next);
  }
  function cancel() {
    const id = request.current;
    request.current = '';
    if (id) void invoke('cancel', { id });
    setProgress(null);
  }
  async function run() {
    if (request.current || !valid || (op === 'ask' && !question.trim())) return;
    const id = crypto.randomUUID();
    request.current = id;
    reset();
    setProgress(0);
    try {
      const result = await invoke<Report>('discover', {
        id, query, operation: op, question: op === 'ask' ? question.trim() : '',
        files: selected.map(({ path, modified, size }) => ({ path, modified, size })),
      });
      if (request.current === id) setReport(result);
    } catch (e) {
      if (request.current === id) setError(String(e));
    } finally {
      if (request.current === id) { request.current = ''; setProgress(null); }
    }
  }
  return <SearchDialog className="explore" title="Explore files" showCloseLabel onClose={onClose}>
    <div className="explore-body">
      <Selection files={files} selection={selection} limit={limit} disabled={pending} update={choose} />
      <div className="explore-main">
        <div role="group" aria-label="Document tools" className="explore-tools">
          {tabs.map(key => {
            const { name, icon: Icon } = tools[key];
            return <button key={key} disabled={pending} aria-pressed={key === 'duplicates' ? dup : op === key}
              onClick={() => switchTool(key === 'duplicates' && dup ? op : key)}><Icon />{name}</button>;
          })}
        </div>
        <form className={'explore-controls mode-' + op} onSubmit={event => { event.preventDefault(); void run(); }}>
          {dup && <label className="explore-row"><input type="checkbox" checked={op === 'duplicates'} disabled={pending}
            onChange={e => switchTool(e.target.checked ? 'duplicates' : 'exact')} />Also check for similar text</label>}
          <p>{hint}</p>
          {dup && <p>Exact checks read same-size originals, including in Local mode. No files are deleted.</p>}
          {op === 'compare' && selected.length === 2 && <div className="explore-row pair">
            <b title={selected[0].path}>{selected[0].name}</b>
            <button type="button" title="Swap versions" aria-label="Swap versions" disabled={pending}
              onClick={() => choose(new Set([selected[1], selected[0]]))}><ArrowLeftRight /></button>
            <b title={selected[1].path}>{selected[1].name}</b>
          </div>}
          <div className="explore-row">
            {op === 'ask' && <input aria-label="Your question" autoFocus maxLength={500} placeholder="When is payment due?"
              disabled={pending} value={question} onChange={e => { reset(); setQuestion(e.target.value); }} />}
            {!valid && <span className="selection-help">{selected.length > limit ? 'Choose at most ' + limit + ' files.' :
              selection.size === 0 && !dup && op !== 'compare' ? 'Choose a file.' : 'Choose two files' + (dup ? ' or more.' : '.')}</span>}
            <span className="spacer" />
            {pending ? <button type="button" className="stop-explore" onClick={cancel}>Stop</button> :
              <button type="submit" className="primary" aria-label={op === 'ask' ? 'Ask question' : action}
                disabled={!valid || (op === 'ask' && !question.trim())}>{action}</button>}
          </div>
        </form>
        <div className="explore-output" key={op + (report ? '-result' : '')} aria-busy={pending}>
          {pending && <div role="status">Checking files… {progress} of {selected.length}
            <progress max={selected.length} value={progress || undefined} /></div>}
          {error && <div role="alert">{error}</div>}
          {report && <DiscoveryResults report={report} files={selected} actions={actions} op={op} />}
          {!report && !error && !pending && <div className="explore-intro">
            <ShieldCheck /><strong>On this device</strong>
            <p>{query.mode === 'local' && op !== 'exact' ? 'Document text comes from your local cache.' :
              'Only the files you select are checked. Nothing is uploaded.'}</p>
          </div>}
        </div>
      </div>
    </div>
  </SearchDialog>;
}

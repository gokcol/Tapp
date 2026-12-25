import React, { useId, useLayoutEffect, useRef, useState } from 'react';
import { IMAGE_EXTENSIONS } from '../parser.mjs';
import { resolveRule } from '../filterRules';
import {
  Check, CalendarDays, FileCode2, Presentation, Sheet, BookOpen, FileText, FileSpreadsheet, FileType, NotebookText, FolderOpen, HardDrive, Image, LoaderCircle,
  FileArchive, Mail, RotateCcw, Search, SearchX, SlidersHorizontal, X,
} from 'lucide-react';

export type Rule = { field: string; op: string; value: string };
export type SearchPhase = 'idle' | 'running' | 'finished' | 'stopped' | 'failed';

// The quick choices produce ordinary rules, so they remain editable and portable.
export const presets = [
  { id: 'pdf', name: 'PDF documents', hint: 'Files ending in .pdf', icon: FileText,
    rule: () => ({ field: 'extension', op: 'equals', value: 'pdf' }) },
  { id: 'images', name: 'Images', hint: 'JPG, PNG, HEIC and more', icon: Image,
    rule: () => ({ field: 'extension', op: 'regex', value: IMAGE_EXTENSIONS }) },
  { id: 'week', name: 'Recently modified', hint: 'In the last 7 days', icon: CalendarDays,
    rule: () => resolveRule('week', new Date()) },
  { id: 'large', name: 'Large files', hint: 'Larger than 100 MB', icon: HardDrive,
    rule: () => ({ field: 'size', op: 'greater', value: '100000000' }) },
  { id: 'folders', name: 'Folders only', hint: '', icon: FolderOpen,
    rule: () => ({ field: 'kind', op: 'equals', value: 'folder' }) },
  { id: 'docx', name: 'Word documents', hint: 'DOC and DOCX files', icon: FileType,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'doc, docx' }) },
  { id: 'text', name: 'Text & Markdown', hint: 'TXT, MD and Markdown', icon: NotebookText,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'txt, md, markdown' }) },
  { id: 'csv', name: 'Delimited text', hint: 'CSV and TSV files', icon: FileSpreadsheet,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'csv, tsv' }) },
  { id: 'sheets', name: 'Spreadsheets', hint: 'XLSX, XLS, XLSM and ODS', icon: Sheet,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'xlsx, xls, xlsm, ods' }) },
  { id: 'slides', name: 'Presentations', hint: 'PowerPoint and ODP', icon: Presentation,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'ppt, pps, pptx, ppsx, odp' }) },
  { id: 'odt', name: 'OpenDocument text', hint: 'ODT paragraphs and tables', icon: BookOpen,
    rule: () => ({ field: 'extension', op: 'equals', value: 'odt' }) },
  { id: 'mail', name: 'Email messages', hint: 'EML and MSG', icon: Mail,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'eml, msg' }) },
  { id: 'books', name: 'Books & rich text', hint: 'EPUB and RTF', icon: BookOpen,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'epub, rtf' }) },
  { id: 'zip', name: 'ZIP archives', hint: 'Documents inside ZIP files', icon: FileArchive,
    rule: () => ({ field: 'extension', op: 'equals', value: 'zip' }) },
  { id: 'markup', name: 'Web & XML', hint: 'HTML, HTM and XML', icon: FileCode2,
    rule: () => ({ field: 'extension', op: 'equals_any', value: 'html, htm, xml' }) },
];
const documentPresets = presets.filter(p => ['pdf', 'docx', 'text', 'csv', 'sheets', 'slides', 'odt', 'markup', 'mail', 'books', 'zip'].includes(p.id));
const defaultPresets = presets.slice(0, 4);

export function EmptyResults({ phase, filtered, dirty, hasRules, error, documents, meaning, smart, expression, onClearFilter, onEdit, onPreset, isApplied, onStart, onChoose, canRun }: {
  phase: SearchPhase; filtered: boolean; dirty: boolean; hasRules: boolean; error: string;
  documents: boolean; meaning?: boolean; smart?: boolean; expression?: boolean;
  onClearFilter: () => void; onEdit: () => void; onPreset: (id: string) => void;
  onStart: () => void; onChoose: () => void; canRun: boolean; isApplied: (id: string) => boolean;
}) {
  if (filtered) return <div className="empty-state">
    <SearchX /><h2>No results match this filter</h2>
    <button className="secondary" onClick={onClearFilter}>Clear filter</button>
  </div>;
  if (phase === 'running') return <div className="empty-state">
    <LoaderCircle className="spin" /><h2>Searching…</h2><p>Matches will appear here as they’re found.</p>
  </div>;
  if (phase !== 'idle' && !dirty) {
    const failed = phase === 'failed';
    return <div className="empty-state">
      <SearchX />
      <h2>{failed ? 'Couldn’t start the search' : phase === 'stopped' ? 'Search stopped' : 'No matches found'}</h2>
      <p>{failed ? error : phase === 'stopped' ? 'Run the search again to see all matches.' : 'Try a different folder or change your search criteria.'}</p>
      {documents && phase === 'finished' && <p>Scanned images need OCR. Only readable document text is searched.</p>}
      <div className="empty-actions">
        <button className="secondary" onClick={onChoose}><FolderOpen />Change folder</button>
        {hasRules && <button className="secondary" onClick={onEdit}><SlidersHorizontal />Edit rules</button>}
        {phase === 'stopped' && <button className="secondary" disabled={!canRun} onClick={onStart}><RotateCcw />Search again</button>}
      </div>
    </div>;
  }
  return <div className="quick-start">
    <div className="quick-heading">
      <h2>{smart ? 'Search by topic' : meaning ? 'Search by meaning' : expression ? 'Search with an expression' : documents ? 'Search inside documents' : hasRules ? 'Refine your search' : 'Quick searches'}</h2>
      <p>{smart ? 'Try “Travel expenses in Germany from the last two years”. Review the filters above. An optional offline model adds matches by meaning.' : expression ? 'Try (invoice OR receipt) AND NOT draft. Choose a file type below to narrow the search.' : meaning ? 'Describe a topic. Related passages appear first. Set up the model in Index & OCR.' : documents ? 'Enter a phrase above. Optionally narrow the search to one format.' :
        hasRules ? 'Add a filter or press Enter to search.' : 'Choose a starting point or type a filename above.'}</p>
    </div>
    <div className={documents ? 'presets formats' : 'presets'}>
      {(documents ? documentPresets : defaultPresets).map(({ id, name, hint, icon: Icon }) => {
        const active = isApplied(id);
        return <button key={id} aria-pressed={active} onClick={() => onPreset(id)} className={'preset ' + id}>
          <span className="preset-icon"><Icon /></span>
          <span><b>{name}</b><small>{hint}</small></span>{active && <Check />}
        </button>;
      })}
    </div>
  </div>;
}

export function SearchDialog({ title, onClose, children, className, busy = false, showCloseLabel = false }: {
  title: string; onClose: () => void; children: React.ReactNode; className?: string;
  busy?: boolean; showCloseLabel?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useLayoutEffect(() => {
    const el = dialog.current!;
    const opener = document.activeElement;
    el.showModal();
    const target = el.querySelector<HTMLElement>('[data-dialog-focus]') ?? el.querySelector('h2')!;
    target.focus();
    if (target instanceof HTMLInputElement && target.type === 'text') target.select();
    return () => {
      // Close before React detaches the modal so the browser can restore focus.
      el.close();
      if (opener instanceof HTMLElement && opener.isConnected && opener !== document.body) {
        opener.focus({ preventScroll: true });
      }
      if (document.activeElement === document.body) {
        document.querySelector<HTMLInputElement>('[aria-label="Search query"]')?.focus({ preventScroll: true });
      }
    };
  }, []);
  return <dialog ref={dialog} className={className} aria-labelledby={titleId} aria-busy={busy}
    onCancel={event => {
      // Let React own dismissal, including while a settings change is being committed.
      event.preventDefault();
      if (!busy) onClose();
    }}>
    <div className="dialog-title"><h2 tabIndex={-1} id={titleId}>{title}</h2>
      <button type="button" className="dialog-close" disabled={busy} onClick={onClose}
        title="Close (Esc)" aria-label="Close" aria-keyshortcuts="Escape">
        {showCloseLabel && 'Close'}<X aria-hidden="true" />
      </button>
    </div>
    {children}
  </dialog>;
}

export function SaveSearchDialog({ initialName, scope, onSave, onClose }: {
  initialName: string; scope: string; onSave: (name: string) => void; onClose: () => void;
}) {
  const [name, setName] = useState(initialName);
  return <SearchDialog title="Save search" onClose={onClose}>
    <form onSubmit={event => { event.preventDefault(); if (name.trim()) onSave(name.trim()); }}>
      <label>Search name<input data-dialog-focus required maxLength={100} value={name} onChange={e => setName(e.target.value)} /></label>
      <p><Search />{scope}</p>
      <div className="dialog-actions">
        <button type="button" onClick={onClose}>Cancel</button>
        <button className="primary" type="submit" disabled={!name.trim()}>Save</button>
      </div>
    </form>
  </SearchDialog>;
}

export function DeleteSavedDialog({ kind, name, onClose, onDelete }: {
  kind: 'saved search' | 'custom filter'; name: string; onClose: () => void; onDelete: () => void;
}) {
  return <SearchDialog title={'Delete ' + kind + '?'} onClose={onClose}>
    <p>Remove “{name}” from your {kind === 'saved search' ? 'saved searches' : 'custom filters'}? Your files and current search will stay as they are.</p>
    <div className="dialog-actions">
      <button type="button" data-dialog-focus onClick={onClose}>Cancel</button>
      <button type="button" className="stop" onClick={onDelete}>
        {kind === 'saved search' ? 'Delete search' : 'Delete filter'}
      </button>
    </div>
  </SearchDialog>;
}

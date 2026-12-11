import React from 'react';
import { File, Folder, ScanSearch } from 'lucide-react';
import { ResultActions, FileActions } from './ResultActions';

type Row = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };

type Props = {
  rows: Row[];
  sort: string;
  ascending: boolean;
  setSort: (v: string) => void;
  setAscending: (v: boolean) => void;
  selected: Row | null;
  setSelected: (r: Row | null) => void;
  busy: boolean;
  actions: FileActions;
  compact: boolean;
  searchId: string;
};

const ROW_HEIGHT = 54;
const BUFFER = 5;

function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  if (n < 1e6) return `${(n / 1000).toFixed(1)} KB`;
  if (n < 1e9) return `${(n / 1e6).toFixed(1)} MB`;
  return `${(n / 1e9).toFixed(1)} GB`;
}

export function ResultsList({ rows, sort, ascending, setSort, setAscending, selected, setSelected, busy, actions, compact, searchId }: Props) {
  const rowHeight = compact ? 38 : ROW_HEIGHT;
  const [menu, setMenu] = React.useState<{ file: Row; x: number; y: number } | null>(null);
  const menuRef = React.useRef<HTMLDivElement>(null);
  React.useEffect(() => {
    if (!menu) return;
    menuRef.current?.querySelector('button')?.focus();
    const close = (e: PointerEvent) => { if (!menuRef.current?.contains(e.target as Node)) setMenu(null); };
    const escape = (e: KeyboardEvent) => { if (e.key === 'Escape') { setMenu(null); viewportRef.current?.focus(); } };
    window.addEventListener('pointerdown', close);
    window.addEventListener('keydown', escape);
    return () => { window.removeEventListener('pointerdown', close); window.removeEventListener('keydown', escape); };
  }, [menu]);
  const sorted = React.useMemo(() => [...rows].sort((a, b) => {
    const x = a[sort as keyof Row] ?? '';
    const y = b[sort as keyof Row] ?? '';
    return (typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y))) * (ascending ? 1 : -1);
  }), [rows, sort, ascending]);

  const [offset, setOffset] = React.useState(0);
  const [viewportHeight, setViewportHeight] = React.useState(1000);
  const viewportRef = React.useRef<HTMLDivElement>(null);
  React.useEffect(() => {
    if (!viewportRef.current || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(([entry]) => setViewportHeight(entry.contentRect.height));
    observer.observe(viewportRef.current);
    return () => observer.disconnect();
  }, []);
  React.useEffect(() => {
    setOffset(0);
    setMenu(null);
    if (viewportRef.current) viewportRef.current.scrollTop = 0;
  }, [searchId, compact, sort, ascending]);

  const first = Math.max(0, Math.floor(offset / rowHeight) - BUFFER);
  const visible = sorted.slice(first, first + Math.ceil(viewportHeight / rowHeight) + BUFFER * 2);

  return (
    <section className="listing">
      <div className="columns">
        {['name', 'modified', 'size'].map(f => (
          <button key={f} onClick={() => { setAscending(sort === f ? !ascending : true); setSort(f); }}>
            {f} {sort === f ? (ascending ? '↑' : '↓') : ''}
          </button>
        ))}
      </div>

      <div className="scroll" ref={viewportRef} tabIndex={0} aria-label="Search results"
        onScroll={e => { setOffset(e.currentTarget.scrollTop); setMenu(null); }}
        onKeyDown={e => {
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
            e.preventDefault();
            const current = sorted.findIndex(r => r.path === selected?.path);
            const index = e.key === 'Home' ? 0 : e.key === 'End' ? sorted.length - 1 : Math.max(0, Math.min(sorted.length - 1, current + (e.key === 'ArrowDown' ? 1 : -1)));
            if (!sorted[index]) return;
            setSelected(sorted[index]);
            const viewport = viewportRef.current!;
            if (index * rowHeight < viewport.scrollTop) viewport.scrollTop = index * rowHeight;
            else if ((index + 1) * rowHeight > viewport.scrollTop + viewport.clientHeight) viewport.scrollTop = (index + 1) * rowHeight - viewport.clientHeight;
            setOffset(viewport.scrollTop);
          } else if (e.key === 'Enter' && selected) { e.preventDefault(); actions.onOpen(selected.path); }
          else if ((e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) && selected) {
            e.preventDefault(); const rect = viewportRef.current!.getBoundingClientRect();
            setMenu({ file: selected, x: rect.left + 24, y: rect.top + 24 });
          }
        }}>
        {!rows.length && (
          <div className="empty">
            <ScanSearch size={42} />
            <h2>{busy ? 'Looking for your files…' : 'A place for every file.'}</h2>
            <p>{busy ? 'Matches appear as they are found.' : 'Choose a location, add rules, and search.'}</p>
          </div>
        )}

        <div style={{ height: sorted.length * rowHeight, position: 'relative' }}>
          {visible.map((r, i) => (
            <button
              className={'row ' + (selected?.path === r.path ? 'selected' : '')}
              key={r.path}
              style={{ position: 'absolute', top: (first + i) * rowHeight, height: rowHeight }}
              title={r.path}
              aria-pressed={selected?.path === r.path}
              onClick={() => setSelected(r)}
              onDoubleClick={() => actions.onReveal(r.path)}
              onContextMenu={e => { e.preventDefault(); setSelected(r); setMenu({ file: r, x: e.clientX, y: e.clientY }); }}
            >
              <div className="filename">
                {r.kind === 'folder' ? <Folder /> : <File />}
                <span><b>{r.name}</b><small>{r.path}</small></span>
              </div>
              <span>{new Date(r.modified).toLocaleDateString()}</span>
              <span>{r.kind === 'folder' ? 'Folder' : bytes(r.size)}</span>
            </button>
          ))}
        </div>
      </div>
      {menu && <div className="context-menu" ref={menuRef} role="dialog" aria-label="File actions"
        style={{ left: Math.max(8, Math.min(menu.x, window.innerWidth - 248)), top: Math.max(8, Math.min(menu.y, window.innerHeight - 300)) }}
        onClick={() => { setMenu(null); viewportRef.current?.focus(); }}
        onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setMenu(null); }}>
        <ResultActions file={menu.file} actions={actions} />
      </div>}
    </section>
  );
}

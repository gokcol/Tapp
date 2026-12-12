import React from 'react';
import { ArrowDown, ArrowUp, Ellipsis } from 'lucide-react';
import { containingFolder } from '../locations.mjs';
import { ResultActions, FileActions, FileIcon, FileRow, fileSize } from './ResultActions';

type Props = {
  rows: FileRow[];
  sort: string;
  ascending: boolean;
  setSort: (v: string) => void;
  setAscending: (v: boolean) => void;
  selected: FileRow | null;
  setSelected: (r: FileRow | null) => void;
  busy: boolean;
  actions: FileActions;
  compact: boolean;
  folderSizes: boolean;
  searchId: string;
  emptyState: React.ReactNode;
  focusFirst: React.Ref<() => void>;
};

type Menu = { file: FileRow; x: number; y: number };
const BUFFER = 5;
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
const dates = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

function FileMenu({ menu, actions, onClose }: {
  menu: Menu; actions: FileActions; onClose: (restoreFocus: boolean) => void;
}) {
  const menuRef = React.useRef<HTMLDivElement>(null);
  React.useLayoutEffect(() => {
    const panel = menuRef.current!;
    const bounds = panel.getBoundingClientRect();
    panel.style.left = `${Math.max(8, Math.min(menu.x, window.innerWidth - bounds.width - 8))}px`;
    panel.style.top = `${Math.max(8, Math.min(menu.y, window.innerHeight - bounds.height - 8))}px`;
    panel.querySelector('button')?.focus({ preventScroll: true });
  }, [menu]);

  React.useEffect(() => {
    const dismiss = () => onClose(false);
    const outside = (e: Event) => { if (!menuRef.current?.contains(e.target as Node)) dismiss(); };
    window.addEventListener('pointerdown', outside);
    window.addEventListener('focusin', outside);
    window.addEventListener('blur', dismiss);
    window.addEventListener('resize', dismiss);
    return () => {
      window.removeEventListener('pointerdown', outside);
      window.removeEventListener('focusin', outside);
      window.removeEventListener('blur', dismiss);
      window.removeEventListener('resize', dismiss);
    };
  }, [onClose]);

  const navigate = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onClose(true);
      return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault();
    const items = Array.from(e.currentTarget.querySelectorAll('button'));
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 :
      (current + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    items[next]?.focus();
  };

  return (
    <div ref={menuRef} className="context-menu" role="dialog" aria-label="File actions"
      onKeyDown={navigate}
      onClick={e => {
        // An action such as “Use as search folder” may already have moved focus to the query.
        onClose(e.currentTarget.contains(document.activeElement));
      }}>
      <ResultActions file={menu.file} actions={actions} />
    </div>
  );
}

export function ResultsList({
  rows, sort, ascending, setSort, setAscending, selected, setSelected, busy, actions, compact, folderSizes, searchId, emptyState, focusFirst,
}: Props) {
  const rowHeight = compact ? 38 : 54;
  const [menu, setMenu] = React.useState<Menu | null>(null);
  const [offset, setOffset] = React.useState(0);
  const [viewportHeight, setViewportHeight] = React.useState(1000);
  const viewportRef = React.useRef<HTMLDivElement>(null);
  const activeRow = React.useRef<HTMLButtonElement>(null);
  const pendingFocus = React.useRef(false);
  const sorted = React.useMemo(() => {
    const direction = ascending ? 1 : -1;
    return [...rows].sort((a, b) => {
      const diff = sort === 'size' ? a.size - b.size : sort === 'modified' ? a.modified - b.modified : 0;
      return (diff || names.compare(a.name, b.name) || names.compare(a.path, b.path)) * direction;
    });
  }, [rows, sort, ascending]);

  React.useImperativeHandle(focusFirst, () => () => {
    if (!sorted.length || !viewportRef.current) return;
    viewportRef.current.scrollTop = 0;
    setOffset(0);
    if (activeRow.current && selected === sorted[0]) {
      activeRow.current.focus({ preventScroll: true });
    } else {
      pendingFocus.current = true;
      setSelected(sorted[0]);
    }
  }, [sorted, selected, setSelected]);

  React.useEffect(() => {
    if (!viewportRef.current || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(([entry]) => setViewportHeight(entry.contentRect.height));
    observer.observe(viewportRef.current);
    return () => observer.disconnect();
  }, []);
  React.useLayoutEffect(() => {
    setOffset(0);
    setMenu(null);
    if (viewportRef.current) viewportRef.current.scrollTop = 0;
  }, [searchId, sort, ascending]);
  // Keep the same first visible item when switching density.
  const previousHeight = React.useRef(rowHeight);
  React.useLayoutEffect(() => {
    const viewport = viewportRef.current!;
    if (previousHeight.current !== rowHeight) {
      viewport.scrollTop = Math.floor(viewport.scrollTop / previousHeight.current) * rowHeight;
      previousHeight.current = rowHeight;
      setOffset(viewport.scrollTop);
      setMenu(null);
    }
  }, [rowHeight]);
  React.useLayoutEffect(() => {
    if (pendingFocus.current) {
      activeRow.current?.focus({ preventScroll: true });
      pendingFocus.current = false;
    }
  });

  const closeMenu = React.useCallback((restoreFocus: boolean) => {
    setMenu(null);
    if (restoreFocus) (activeRow.current ?? viewportRef.current)?.focus({ preventScroll: true });
  }, []);
  const showMenu = (file: FileRow, position: Pick<Menu, 'x' | 'y'>) => {
    setSelected(file);
    setMenu({ file, ...position });
  };
  const navigate = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!sorted.length || (e.target as HTMLElement).closest('.row-actions')) return;
    const viewport = e.currentTarget;
    const modifier = e.ctrlKey || e.metaKey;
    if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageUp', 'PageDown'].includes(e.key)) {
      e.preventDefault();
      const current = sorted.findIndex(r => r.path === selected?.path);
      const page = Math.max(1, Math.floor(viewport.clientHeight / rowHeight) - 1);
      const step = e.key === 'PageUp' ? -page : e.key === 'PageDown' ? page : e.key === 'ArrowUp' ? -1 : 1;
      const index = e.key === 'Home' ? 0 : e.key === 'End' ? sorted.length - 1 :
        Math.max(0, Math.min(sorted.length - 1, current + step));
      pendingFocus.current = true;
      setSelected(sorted[index]);
      if (index * rowHeight < viewport.scrollTop) viewport.scrollTop = index * rowHeight;
      else if ((index + 1) * rowHeight > viewport.scrollTop + viewport.clientHeight) {
        viewport.scrollTop = (index + 1) * rowHeight - viewport.clientHeight;
      }
      setOffset(viewport.scrollTop);
    } else if (selected && e.key === 'Enter') {
      e.preventDefault();
      if (!e.repeat) (modifier ? actions.onReveal : actions.onOpen)(selected.path);
    } else if (selected && modifier && e.key.toLowerCase() === 'c') {
      e.preventDefault();
      actions.onCopy(selected.path);
    } else if (selected && (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) {
      e.preventDefault();
      const rect = (activeRow.current ?? viewport).getBoundingClientRect();
      showMenu(selected, { x: rect.left + 32, y: rect.top + 24 });
    }
  };

  const first = Math.max(0, Math.floor(offset / rowHeight) - BUFFER);
  const visible = sorted.slice(first, first + Math.ceil(viewportHeight / rowHeight) + BUFFER * 2);
  const SortArrow = ascending ? ArrowUp : ArrowDown;

  return (
    <>
      <section className="listing" aria-label="Results">
        {!!rows.length && <div className="columns">
          {['name', 'modified', 'size'].map(field => (
            <button key={field} className={`column-${field}`}
              aria-label={`Sort by ${field}${sort === field ? ascending ? ', ascending' : ', descending' : ''}`}
              onClick={() => { setAscending(sort === field ? !ascending : true); setSort(field); }}>
              {field}{sort === field && <SortArrow aria-hidden="true" />}
            </button>
          ))}
        </div>}
        <div className="scroll" ref={viewportRef} role="group" tabIndex={rows.length ? 0 : -1} aria-label="Search results"
          aria-busy={busy} onKeyDown={navigate}
          onScroll={e => { setOffset(e.currentTarget.scrollTop); setMenu(null); }}>
          {!rows.length ? emptyState : (
            <div style={{ height: sorted.length * rowHeight, position: 'relative' }}>
              {visible.map((r, i) => {
                const active = selected?.path === r.path;
                return (
                  <div className="result-item" key={r.path}
                    style={{ top: (first + i) * rowHeight, height: rowHeight }}>
                    <button className={'row' + (active ? ' selected' : '')}
                      ref={active ? activeRow : null} tabIndex={-1}
                      style={{ height: rowHeight }} title={r.path} aria-pressed={active}
                      onClick={e => { setSelected(r); e.currentTarget.focus({ preventScroll: true }); }}
                      onDoubleClick={() => actions.onReveal(r.path)}
                      onContextMenu={e => { e.preventDefault(); showMenu(r, { x: e.clientX, y: e.clientY }); }}>
                      <span className="filename">
                        <FileIcon file={r} />
                        <span className="filename-text">
                          <b dir="auto">{r.name}</b>
                          {!compact && <small><bdi>{containingFolder(r.path)}</bdi></small>}
                        </span>
                      </span>
                      <span className="column-modified" title={r.modified ? new Date(r.modified).toLocaleString() : ''}>
                        {r.modified ? dates.format(r.modified) : '—'}
                      </span>
                      <span className="column-size" title={r.kind === 'folder' && folderSizes ? 'Total size of files included in the scan' : undefined}>
                        {r.kind === 'folder' && !folderSizes ? 'Folder' : fileSize(r.size)}
                      </span>
                    </button>
                    <button className="row-actions" aria-label={`Actions for result ${first + i + 1}`}
                      title="File actions (Shift+F10)" tabIndex={active ? 0 : -1}
                      aria-haspopup="dialog" aria-expanded={menu?.file.path === r.path}
                      onClick={e => {
                        const rect = e.currentTarget.getBoundingClientRect();
                        showMenu(r, { x: rect.left, y: rect.bottom });
                      }}>
                      <Ellipsis />
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </section>
      {menu && <FileMenu menu={menu} actions={actions} onClose={closeMenu} />}
    </>
  );
}

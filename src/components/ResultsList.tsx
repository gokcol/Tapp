import React from 'react';
import { ArrowDown, ArrowUp, Ellipsis } from 'lucide-react';
import { containingFolder } from '../locations.mjs';
import { ResultActions, FileActions, FileIcon, FileRow, fileSize, MatchPreview } from './ResultActions';

type Props = {
  rows: FileRow[];
  sort: string;
  ascending: boolean;
  sortBy: (field: string) => void;
  selected: FileRow | null;
  setSelected: (r: FileRow | null) => void;
  busy: boolean;
  actions: FileActions;
  compact: boolean;
  textSize?: 'default' | 'large' | 'extra';
  folderSizes: boolean;
  searchId: string;
  emptyState: React.ReactNode;
  focusFirst: React.Ref<() => void>;
};

type Menu = { file: FileRow; x: number; y: number };
const BUFFER = 5;
const ROW_HEIGHTS = {
  default: { normal: 54, compact: 38 },
  large: { normal: 60, compact: 42 },
  extra: { normal: 66, compact: 46 },
};
const dates = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

export function RankingPreview({ rows }: { rows: FileRow[] }) {
  return <div className="ranking-preview">
    <h2>Best matches so far</h2>
    <p>Ranking is still changing. Stop to work with the current matches.</p>
    <ol>
      {rows.map(file => <li className="filename" key={file.path} title={file.path}>
        <FileIcon file={file} />
        <span className="filename-text">
          <b dir="auto">{file.name}</b>
          {file.previews?.[0] ? <InlinePreview preview={file.previews[0]} /> : <small dir="auto">{file.path}</small>}
        </span>
        {file.similarity != null && <span>{Math.round(file.similarity * 100)}%</span>}
      </li>)}
    </ol>
  </div>;
}

function InlinePreview({ preview }: { preview: MatchPreview }) {
  // Keep virtualized rows on one line. The inspector preserves the original
  // whitespace for reading and copying the excerpt.
  const singleLine = (s: string) => s.replace(/\s+/gu, ' ');
  return (
    <small className="inline-preview">
      <span className="preview-location">{preview.location}</span>
      <span className="preview-before"><bdi>{singleLine(preview.before)}</bdi></span>
      <mark dir="auto">{singleLine(preview.hit)}</mark>
      <span className="preview-after" dir="auto">{singleLine(preview.after)}</span>
    </small>
  );
}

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
    if (e.key === 'Escape' || e.key === 'Tab') {
      if (e.key === 'Escape') e.preventDefault();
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
    <div ref={menuRef} className="context-menu" role="menu" aria-label="File actions"
      onKeyDown={navigate}
      onClick={e => {
        // An action such as “Use as search folder” may already have moved focus to the query.
        onClose(e.currentTarget.contains(document.activeElement));
      }}>
      <ResultActions file={menu.file} actions={actions} />
    </div>
  );
}

export const ResultsList = React.memo(function ResultsList({
  rows, sort, ascending, sortBy, selected, setSelected, busy, actions, compact,
  textSize = 'default', folderSizes, searchId, emptyState, focusFirst,
}: Props) {
  const rowHeight = ROW_HEIGHTS[textSize][compact ? 'compact' : 'normal'];
  const [menu, setMenu] = React.useState<Menu | null>(null);
  // Store the row index so a density or font change can retain the same
  // first visible file, even if the browser clamps the old pixel offset.
  const [topRow, setTopRow] = React.useState(0);
  const [viewportHeight, setViewportHeight] = React.useState(1000);
  const viewportRef = React.useRef<HTMLDivElement>(null);
  const activeRow = React.useRef<HTMLButtonElement>(null);
  const pendingFocus = React.useRef(false);

  React.useImperativeHandle(focusFirst, () => () => {
    if (!rows.length || !viewportRef.current) return;
    viewportRef.current.scrollTop = 0;
    setTopRow(0);
    if (activeRow.current && selected === rows[0]) {
      activeRow.current.focus({ preventScroll: true });
    } else {
      pendingFocus.current = true;
      setSelected(rows[0]);
    }
  }, [rows, selected, setSelected]);

  React.useEffect(() => {
    if (!viewportRef.current || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(([entry]) => setViewportHeight(entry.contentRect.height));
    observer.observe(viewportRef.current);
    return () => observer.disconnect();
  }, []);
  const previous = React.useRef({ searchId, sort, ascending, rowHeight });
  React.useLayoutEffect(() => {
    const last = previous.current;
    const reset = last.searchId !== searchId || last.sort !== sort || last.ascending !== ascending;
    if (!reset && last.rowHeight === rowHeight) return;
    previous.current = { searchId, sort, ascending, rowHeight };
    const viewport = viewportRef.current!;
    viewport.scrollTop = reset ? 0 : topRow * rowHeight;
    setTopRow(Math.floor(viewport.scrollTop / rowHeight));
    setMenu(null);
  }, [searchId, sort, ascending, rowHeight, topRow]);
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
    if (!rows.length || (e.target as HTMLElement).closest('.row-actions')) return;
    const viewport = e.currentTarget;
    const modifier = e.ctrlKey || e.metaKey;
    if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageUp', 'PageDown'].includes(e.key)) {
      e.preventDefault();
      const current = selected ? rows.indexOf(selected) : -1;
      const page = Math.max(1, Math.floor(viewport.clientHeight / rowHeight) - 1);
      const step = e.key === 'PageUp' ? -page : e.key === 'PageDown' ? page : e.key === 'ArrowUp' ? -1 : 1;
      const index = e.key === 'Home' ? 0 : e.key === 'End' ? rows.length - 1 :
        Math.max(0, Math.min(rows.length - 1, current + step));
      pendingFocus.current = true;
      setSelected(rows[index]);
      if (index * rowHeight < viewport.scrollTop) viewport.scrollTop = index * rowHeight;
      else if ((index + 1) * rowHeight > viewport.scrollTop + viewport.clientHeight) {
        viewport.scrollTop = (index + 1) * rowHeight - viewport.clientHeight;
      }
      setTopRow(Math.floor(viewport.scrollTop / rowHeight));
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

  const first = Math.max(0, topRow - BUFFER);
  const visible = rows.slice(first, first + Math.ceil(viewportHeight / rowHeight) + BUFFER * 2);
  const SortArrow = ascending ? ArrowUp : ArrowDown;

  return (
    <>
      <section className="listing" aria-label="Results">
        {!!rows.length && <div className="columns">
          {['name', 'modified', 'size'].map(field => (
            <button key={field} className={`column-${field}`}
              aria-label={`Sort by ${field}${sort === field ? ascending ? ', ascending' : ', descending' : ''}`}
              onClick={() => sortBy(field)}>
              {field}{sort === field && <SortArrow aria-hidden="true" />}
            </button>
          ))}
        </div>}
        <div className="scroll" ref={viewportRef} role="group" tabIndex={rows.length ? 0 : -1} aria-label="Search results"
          aria-busy={busy} onKeyDown={navigate}
          onScroll={e => { setTopRow(Math.floor(e.currentTarget.scrollTop / rowHeight)); setMenu(null); }}>
          {!rows.length ? emptyState : (
            <div style={{ height: rows.length * rowHeight, position: 'relative' }}>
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
                          {!compact && (r.previews?.[0] ? <InlinePreview preview={r.previews[0]} /> :
                            <small><bdi>{containingFolder(r.path)}</bdi></small>)}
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
                      aria-haspopup="menu" aria-expanded={menu?.file.path === r.path}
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
});

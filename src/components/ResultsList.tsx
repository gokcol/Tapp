import React from 'react';
import { File, ScanSearch } from 'lucide-react';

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
  onReveal: (path: string) => Promise<void>;
  searchId: string;
};

const ROW_HEIGHT = 54;
const VISIBLE_COUNT = 35;
const BUFFER = 5;

function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  if (n < 1e6) return `${(n / 1000).toFixed(1)} KB`;
  if (n < 1e9) return `${(n / 1e6).toFixed(1)} MB`;
  return `${(n / 1e9).toFixed(1)} GB`;
}

export function ResultsList({ rows, sort, ascending, setSort, setAscending, selected, setSelected, busy, onReveal, searchId }: Props) {
  const sorted = React.useMemo(() => [...rows].sort((a, b) => {
    const x = a[sort as keyof Row] ?? '';
    const y = b[sort as keyof Row] ?? '';
    return (typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y))) * (ascending ? 1 : -1);
  }), [rows, sort, ascending]);

  const [offset, setOffset] = React.useState(0);
  const viewportRef = React.useRef<HTMLDivElement>(null);
  React.useEffect(() => {
    setOffset(0);
    if (viewportRef.current) viewportRef.current.scrollTop = 0;
  }, [searchId]);

  const first = Math.max(0, Math.floor(offset / ROW_HEIGHT) - BUFFER);
  const visible = sorted.slice(first, first + VISIBLE_COUNT);

  return (
    <section className="listing">
      <div className="columns">
        {['name', 'modified', 'size'].map(f => (
          <button key={f} onClick={() => { setAscending(sort === f ? !ascending : true); setSort(f); }}>
            {f} {sort === f ? (ascending ? '↑' : '↓') : ''}
          </button>
        ))}
      </div>

      <div className="scroll" ref={viewportRef} onScroll={e => setOffset(e.currentTarget.scrollTop)}>
        {!rows.length && (
          <div className="empty">
            <ScanSearch size={42} />
            <h2>{busy ? 'Looking for your files…' : 'A place for every file.'}</h2>
            <p>{busy ? 'Matches appear as they are found.' : 'Choose a location, add rules, and search.'}</p>
          </div>
        )}

        <div style={{ height: sorted.length * ROW_HEIGHT, position: 'relative' }}>
          {visible.map((r, i) => (
            <button
              className={'row ' + (selected?.path === r.path ? 'selected' : '')}
              key={r.path}
              style={{ position: 'absolute', top: (first + i) * ROW_HEIGHT }}
              onClick={() => setSelected(r)}
              onDoubleClick={() => onReveal(r.path)}
            >
              <div className="filename">
                <File />
                <span><b>{r.name}</b><small>{r.path}</small></span>
              </div>
              <span>{new Date(r.modified).toLocaleDateString()}</span>
              <span>{r.kind === 'folder' ? 'Folder' : bytes(r.size)}</span>
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}

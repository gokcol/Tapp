import React from 'react';

type Row = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };

type Props = {
  file: Row;
  onClose: () => void;
  onReveal: (path: string) => Promise<void>;
};

function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  if (n < 1e6) return `${(n / 1000).toFixed(1)} KB`;
  if (n < 1e9) return `${(n / 1e6).toFixed(1)} MB`;
  return `${(n / 1e9).toFixed(1)} GB`;
}

function date(n: number | null): string {
  return n ? new Date(n).toLocaleString() : 'Unavailable';
}

export function FileDetails({ file, onClose, onReveal }: Props) {
  const copyPath = async () => {
    try { await navigator.clipboard.writeText(file.path); } catch (e) { /* ignore */ }
  };

  return (
    <section className="details">
      <div className="toolbar">
        FILE DETAILS
        <button aria-label="Close details" onClick={onClose}><span className="icon">✕</span></button>
      </div>

      <span className="icon" style={{ fontSize: 48 }}>📄</span>
      <h3>{file.name}</h3>

      <dl>
        <dt>Kind</dt><dd>{file.kind}</dd>
        <dt>Size</dt><dd>{bytes(file.size)}</dd>
        <dt>Modified</dt><dd>{date(file.modified)}</dd>
        <dt>Created</dt><dd>{date(file.created)}</dd>
        <dt>Accessed</dt><dd>{date(file.accessed)}</dd>
      </dl>

      <p style={{ wordBreak: 'break-all', fontSize: 12, color: '#6b7280' }}>{file.path}</p>

      <div style={{ display: 'flex', gap: 8, marginTop: 12 }}>
        <button onClick={() => onReveal(file.path)}>📂 Reveal in folder</button>
        <button onClick={copyPath}>📋 Copy path</button>
      </div>
    </section>
  );
}

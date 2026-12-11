import React from 'react';
import { File, Folder, X } from 'lucide-react';
import { ResultActions, FileActions } from './ResultActions';

type Row = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };

type Props = {
  file: Row;
  onClose: () => void;
  actions: FileActions;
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

export function FileDetails({ file, onClose, actions }: Props) {

  return (
    <section className="details">
      <div className="toolbar">
        FILE DETAILS
        <button aria-label="Close details" onClick={onClose}><X /></button>
      </div>

      {file.kind === 'folder' ? <Folder size={48} /> : <File size={48} />}
      <h3>{file.name}</h3>

      <dl>
        <dt>Kind</dt><dd>{file.kind}</dd>
        <dt>Size</dt><dd>{file.kind === 'folder' ? '—' : bytes(file.size)}</dd>
        <dt>Extension</dt><dd>{file.extension || '—'}</dd>
        <dt>Modified</dt><dd>{date(file.modified)}</dd>
        <dt>Created</dt><dd>{date(file.created)}</dd>
        <dt>Accessed</dt><dd>{date(file.accessed)}</dd>
      </dl>

      <p>{file.path}</p>
      <ResultActions file={file} actions={actions} />
    </section>
  );
}

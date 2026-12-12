import React from 'react';
import { X } from 'lucide-react';
import { ResultActions, FileActions, FileIcon, FileRow, fileSize } from './ResultActions';

type Props = {
  file: FileRow;
  onClose: () => void;
  actions: FileActions;
  folderSizes: boolean;
};

const formatter = new Intl.DateTimeFormat(undefined, {
  day: 'numeric', month: 'short', year: 'numeric', hour: 'numeric', minute: '2-digit',
});

function date(n: number | null) {
  return n ? <time title={new Date(n).toLocaleString()}>{formatter.format(n)}</time> : 'Unavailable';
}

export function FileDetails({ file, onClose, actions, folderSizes }: Props) {
  const panel = React.useRef<HTMLElement>(null);
  React.useLayoutEffect(() => {
    if (panel.current) panel.current.scrollTop = 0;
  }, [file.path]);

  const folder = file.kind === 'folder';
  const kind = folder ? 'Folder' : file.kind === 'symlink' ? 'Symbolic link' :
    file.extension ? `${file.extension.toUpperCase()} file` : 'File';

  return (
    <section ref={panel} className="details" aria-label="File details">
      <div className="details-header">
        Details
        <button aria-label="Close details" title="Close details" onClick={onClose}><X /></button>
      </div>
      <div className="details-name">
        <FileIcon file={file} />
        <div>
          <h3 title={file.name}>{file.name}</h3>
          <div className="details-kind">
            {kind}{(!folder || folderSizes) && <span title={`${file.size.toLocaleString()} bytes`}> · {fileSize(file.size)}{folder && ' scanned'}</span>}
          </div>
        </div>
      </div>
      <ResultActions file={file} actions={actions} group="primary" />
      <dl>
        <dt>Modified</dt><dd>{date(file.modified)}</dd>
        <dt>Created</dt><dd>{date(file.created)}</dd>
        <dt>Accessed</dt><dd>{date(file.accessed)}</dd>
        <dt>Path</dt><dd className="details-path" dir="auto">{file.path}</dd>
      </dl>
      <ResultActions file={file} actions={actions} group="secondary" />
    </section>
  );
}

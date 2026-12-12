import React from 'react';
import { ChevronLeft, ChevronRight, Copy, X } from 'lucide-react';
import { ResultActions, FileActions, FileIcon, FileRow, fileSize, MatchPreview } from './ResultActions';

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

function Metadata({ file }: { file: FileRow }) {
  return <dl>
    <dt>Modified</dt><dd>{date(file.modified)}</dd>
    <dt>Created</dt><dd>{date(file.created)}</dd>
    <dt>Accessed</dt><dd>{date(file.accessed)}</dd>
    <dt>Path</dt><dd className="details-path" dir="auto">{file.path}</dd>
  </dl>;
}

function Excerpts({ previews, total, onCopy }: {
  previews: MatchPreview[]; total: number; onCopy: FileActions['onCopy'];
}) {
  const [position, setPosition] = React.useState(0);
  const index = Math.min(position, previews.length - 1);
  const { before, hit, after, location } = previews[index];
  return (
    <div className="match-preview">
      <div className="match-navigation">
        <span className="preview-location">{location}</span>
        {previews.length > 1 && <div className="match-stepper">
          <button aria-label="Previous match" title="Previous match" disabled={index === 0}
            onClick={() => setPosition(index - 1)}><ChevronLeft /></button>
          <span title="Available excerpts">{index + 1} of {previews.length}</span>
          <button aria-label="Next match" title="Next match" disabled={index + 1 === previews.length}
            onClick={() => setPosition(index + 1)}><ChevronRight /></button>
        </div>}
      </div>
      <p className="match-excerpt" dir="auto" aria-live="polite" aria-atomic="true">{before}<mark>{hit}</mark>{after}</p>
      <div className="match-footer">
        <span>{total.toLocaleString()} {total === 1 ? 'match' : 'matches'}</span>
        <button aria-label="Copy excerpt" onClick={() => onCopy(before + hit + after)}>
          <Copy />Copy excerpt
        </button>
      </div>
    </div>
  );
}

export function FileDetails(props: Props) {
  // A new selection starts with its first excerpt and a fresh scroll position.
  return <Inspector key={props.file.path} {...props} />;
}

const tabs = ['Matches', 'Details'] as const;

function Inspector({ file, onClose, actions, folderSizes }: Props) {
  const id = React.useId();
  const [tab, setTab] = React.useState(0);
  const previews = file.previews ?? [];
  const hasPreviews = previews.length > 0;
  const showMatches = hasPreviews && tab === 0;

  function navigateTabs(e: React.KeyboardEvent<HTMLDivElement>) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault();
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? 1 : 1 - tab;
    setTab(next);
    e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next].focus();
  }

  const folder = file.kind === 'folder';
  const kind = folder ? 'Folder' : file.kind === 'symlink' ? 'Symbolic link' :
    file.extension ? `${file.extension.toUpperCase()} file` : 'File';

  return (
    <section className="details" aria-label="File details">
      <div className="details-header">
        {hasPreviews ? <div className="details-tabs" role="tablist" aria-label="File information" onKeyDown={navigateTabs}>
          {tabs.map((name, i) => (
            <button key={name} id={`${id}-tab-${i}`} role="tab" aria-selected={tab === i}
              aria-controls={`${id}-panel-${i}`} tabIndex={tab === i ? 0 : -1} onClick={() => setTab(i)}>
              {name}
            </button>
          ))}
        </div> : 'Details'}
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
      {hasPreviews && <div id={`${id}-panel-0`} role="tabpanel" aria-labelledby={`${id}-tab-0`} hidden={!showMatches} tabIndex={0}>
        <Excerpts previews={previews} total={file.match_count ?? previews.length} onCopy={actions.onCopy} />
      </div>}
      <ResultActions file={file} actions={actions} group="primary" />
      {hasPreviews ? <div id={`${id}-panel-1`} role="tabpanel" aria-labelledby={`${id}-tab-1`} hidden={showMatches} tabIndex={0}>
        <Metadata file={file} />
      </div> : <Metadata file={file} />}
      <ResultActions file={file} actions={actions} group="secondary" />
    </section>
  );
}

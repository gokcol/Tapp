import React from 'react';
import { ChevronLeft, ChevronRight, Copy, Files, X } from 'lucide-react';
import { ResultActions, FileActions, FileIcon, FileRow, fileSize, MatchPreview } from './ResultActions';

type Props = {
  file: FileRow;
  onClose: () => void;
  actions: FileActions;
  folderSizes: boolean;
  onRelated?: (file: FileRow) => void;
  loadMatches?: (file: FileRow, offset: number) => Promise<{ previews: MatchPreview[]; match_count: number; page_hits?: Record<string, number> }>;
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

// Match the size returned by Rust's match_page. A search row only contains
// the first excerpt and does not determine the inspector's page boundaries.
const MATCH_PAGE_SIZE = 5;

function Excerpts({ file, loadMatches, onCopy, active }: Pick<Props, 'file' | 'loadMatches'> & {
  onCopy: FileActions['onCopy'];
  active: boolean;
}) {
  const initial = file.previews!;
  const total = file.match_count ?? initial.length;
  const [page, setPage] = React.useState({ start: 0, previews: initial, index: 0 });
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState('');
  const { start, previews, index } = page;
  const position = start + index;
  const firstPageSize = Math.min(total, MATCH_PAGE_SIZE);
  const [destinations, setDestinations] = React.useState<Record<string, number>>();
  const unit = file.extension.toLowerCase() === 'pdf' ? 'Page' :
    /^(pptx?|ppsx?|odp)$/i.test(file.extension) ? 'Slide' : file.extension.toLowerCase() === 'epub' ? 'Chapter' : '';
  // A quick sweep through results shouldn't open each file. If the main search
  // is still busy, loadMatches becomes available when it finishes.
  const expand = active && loadMatches && !loading && !error && start === 0 && previews.length < firstPageSize;
  React.useEffect(() => {
    if (!expand) return;
    const timer = setTimeout(() => void jump(position, true), 100);
    return () => clearTimeout(timer);
  }, [expand, position, loadMatches]);

  // Only retain the inspected page. Selecting a new file remounts this panel,
  // so late responses can never replace the new selection's excerpts.
  async function jump(next: number, reload = false) {
    if (loading || next < 0 || next >= total) return;
    setError('');
    if (!reload && next >= start && next < start + previews.length) return setPage({ ...page, index: next - start });
    if (!reload && initial.length === firstPageSize && next < firstPageSize) {
      return setPage({ start: 0, previews: initial, index: next });
    }
    if (!loadMatches) return;
    setLoading(true);
    const offset = Math.floor(next / MATCH_PAGE_SIZE) * MATCH_PAGE_SIZE;
    try {
      const batch = await loadMatches(file, offset);
      if (batch.match_count !== total || batch.previews.length !== Math.min(total - offset, MATCH_PAGE_SIZE)) {
        throw Error('Matches changed. Run the search again.');
      }
      setDestinations(batch.page_hits ?? {});
      setPage({ start: offset, previews: batch.previews, index: next - offset });
    } catch (e) { setError(String(e)); }
    finally { setLoading(false); }
  }
  const { before, hit, after, location } = previews[index];
  return (
    <div className="match-preview" aria-busy={loading}>
      <div className="match-navigation">
        <span className="preview-location">{location}</span>
        {total > 1 && <div className="match-stepper">
          <button aria-label="Previous match" title="Previous match" disabled={loading || position === 0}
            onClick={() => jump(position - 1)}><ChevronLeft /></button>
          <span title="Match number">{position + 1} of {total}</span>
          <button aria-label="Next match" title="Next match" disabled={loading || position + 1 === total || (!loadMatches && index + 1 === previews.length)}
            onClick={() => jump(position + 1)}><ChevronRight /></button>
        </div>}
      </div>
      <p className="match-excerpt" dir="auto" aria-live="polite" aria-atomic="true">{before}<mark>{hit}</mark>{after}</p>
      {previews.length > 1 && <div className="match-list" role="group" aria-label="Matching passages">
        {previews.map((p, i) => <button key={start + i} aria-pressed={i === index} disabled={loading}
          aria-label={'Match ' + (start + i + 1) + ', ' + p.location} onClick={() => jump(start + i)}>
          <span title={p.location}>{p.location}</span>
          <span dir="auto">{Array.from(p.before).slice(-16).join('')}<mark>{p.hit}</mark>{p.after}</span>
        </button>)}
      </div>}
      {total > MATCH_PAGE_SIZE && <div className="match-pages">
        <button disabled={!start || loading || !loadMatches} onClick={() => jump(start - MATCH_PAGE_SIZE)}
          aria-label="Previous page of matches"><ChevronLeft />Previous</button>
        <span>{loading ? 'Loading…' : previews.length === 1 ? start + 1 : (start + 1) + '–' + (start + previews.length)}</span>
        <button disabled={start + MATCH_PAGE_SIZE >= total || loading || !loadMatches}
          onClick={() => jump(start + MATCH_PAGE_SIZE)} aria-label="Next page of matches">Next<ChevronRight /></button>
      </div>}
      {unit && total > MATCH_PAGE_SIZE && (!destinations ?
        <button className="load-locations" disabled={loading || !loadMatches}
          onClick={() => jump(position, true)}>Show matching {unit.toLowerCase()}s</button> :
        Object.keys(destinations).length === 1 ?
          <small>All matches on {unit.toLowerCase()} {Object.keys(destinations)[0]}</small> :
        Object.keys(destinations).length > 1 && <select className="jump-location" aria-label="Jump to matching location"
          disabled={loading || !loadMatches} value="" onChange={e => jump(Number(e.target.value))}>
          <option value="" disabled>Jump to {unit.toLowerCase()}…</option>
          {Object.entries(destinations).map(([n, at]) => <option key={n} value={at}>{unit} {n}</option>)}
        </select>)}
      {error && <p role="alert">{error}</p>}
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

function Inspector({ file, onRelated, loadMatches, onClose, actions, folderSizes }: Props) {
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
        <Excerpts active={showMatches} file={file} loadMatches={loadMatches} onCopy={actions.onCopy} />
      </div>}
      <ResultActions file={file} actions={actions} group="primary" />
      {onRelated && file.kind === 'file' && /^(txt|md|markdown|csv|tsv|docx?|pdf|odt|ods|odp|xlsx?|xlsm|pptx?|ppsx?|html?|xml|msg|epub|eml|rtf|json|log|rst)$/i.test(file.extension) &&
        <button className="find-related" onClick={() => onRelated(file)}
          title="Compare this document with other files in the search folders"><Files />Find related documents</button>}
      {hasPreviews ? <div id={`${id}-panel-1`} role="tabpanel" aria-labelledby={`${id}-tab-1`} hidden={showMatches} tabIndex={0}>
        <Metadata file={file} />
      </div> : <Metadata file={file} />}
      <ResultActions file={file} actions={actions} group="secondary" />
    </section>
  );
}

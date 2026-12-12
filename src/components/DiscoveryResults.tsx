import React, { useState } from 'react';
import { Copy, ExternalLink, FolderOpen } from 'lucide-react';
import type { Operation } from './Explore';
import { fileSize, type FileActions, type FileRow } from './ResultActions';

type Citation = { file: number; location: string; text: string };
type Brief = { file: number; summary: Citation[]; dates: Citation[]; organizations: Citation[]; keywords: Citation[] };
type Group = { kind: 'exact' | 'similar'; files: number[]; score: number };
export type Report = {
  documents: Brief[]; answers: Citation[]; groups: Group[]; checked: number;
  comparison: { added: number; changed: number; removed: number; truncated: boolean;
    changes: [Citation | null, Citation | null][] } | null;
  warnings: [number, string][]; warning_count: number;
};
type Sources = { files: FileRow[]; actions: FileActions };

// Only compare the two visible excerpts (at most 440 characters each).
// Align shared words so separate changes don't obscure unchanged text.
function highlightPair(left: string, right: string) {
  const a = left.match(/\S+/gu) || [], b = right.match(/\S+/gu) || [];
  const cols = b.length + 1;
  const lcs = new Uint16Array((a.length + 1) * cols);
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const n = i * cols + j;
      lcs[n] = a[i - 1] === b[j - 1] ? 1 + lcs[n - cols - 1] : Math.max(lcs[n - 1], lcs[n - cols]);
    }
  }
  const sameLeft = new Set<number>(), sameRight = new Set<number>();
  let i = a.length, j = b.length;
  while (i && j) {
    const n = i * cols + j;
    if (a[i - 1] === b[j - 1]) { sameLeft.add(--i); sameRight.add(--j); }
    else if (lcs[n - 1] > lcs[n - cols]) j--;
    else i--;
  }
  function render(text: string, same: Set<number>) {
    let word = 0;
    return text.split(/(\s+)/u).map((part, index) =>
      !part || index % 2 || same.has(word++) ? part : <mark key={index}>{part}</mark>);
  }
  return [render(left, sameLeft), render(right, sameRight)];
}

function Quote({ citation, files, actions, children }: { citation: Citation; children?: React.ReactNode } & Sources) {
  const file = files[citation.file];
  const source = file.name + ' · ' + citation.location;
  return <div className="quote">
    <div dir="auto">{children ?? citation.text}</div>
    <div className="explore-row citation">
      <button title={file.path + ' · ' + citation.location} onClick={() => actions.onOpen(file.path)}>
        <ExternalLink /><span>{source}</span>
      </button>
      <button aria-label={'Copy citation from ' + source} title="Copy passage with source"
        onClick={() => actions.onCopy(citation.text + '\n' + file.path + ' · ' + citation.location)}><Copy /></button>
      <button title={actions.revealLabel} aria-label={actions.revealLabel + ' · ' + source}
        onClick={() => actions.onReveal(file.path)}><FolderOpen /></button>
    </div>
  </div>;
}

function Summary({ doc, files, actions }: Sources & { doc: Brief }) {
  const file = files[doc.file];
  return <article>
    <strong title={file.path}>{file.name}</strong>
    {doc.summary.map((citation, i) => <Quote key={i} {...{ files, actions, citation }} />)}
    {!doc.summary.length && <p>No complete passages found.</p>}
    {(['dates', 'organizations', 'keywords'] as const).map(type => doc[type].length > 0 &&
      <div className="fact-row" key={type}>
        <b>{type}</b>
        {doc[type].map((item, i) => <button key={i} title={'Open ' + file.path + ' · ' + item.location}
          onClick={() => actions.onOpen(file.path)}><span>{item.text}</span> <small>{item.location}</small></button>)}
      </div>)}
  </article>;
}

function Copies({ group, files, actions }: Sources & { group: Group }) {
  const [page, setPage] = useState(0);
  const count = group.files.length;
  return <article className="copies">
    <strong>{group.kind === 'exact' ? 'Exact copies' : 'Similar text · ≈' + Math.round(group.score * 100) + '%'}
      {' · ' + count.toLocaleString()} files</strong>
    {group.files.slice(page * 20, page * 20 + 20).map(i => {
      const file = files[i];
      return <div className="explore-row" key={i}>
        <button title={file.path} onClick={() => actions.onOpen(file.path)}>
          <ExternalLink /><span className="file-label"><b>{file.name}</b><small><bdi>{file.path}</bdi></small></span>
        </button>
        <small>{fileSize(file.size)}</small>
        <button aria-label={actions.revealLabel + ' · ' + file.name} title={actions.revealLabel}
          onClick={() => actions.onReveal(file.path)}><FolderOpen /></button>
      </div>;
    })}
    {count > 20 && <Pages page={page} setPage={setPage} total={Math.ceil(count / 20)} label="files in group" />}
  </article>;
}

function Pages({ page, total, setPage, label }: {
  page: number; total: number; setPage: (n: number) => void; label: string;
}) {
  return <div className="explore-row page-nav">
    <button disabled={!page} onClick={() => setPage(page - 1)}>Previous {label}</button>
    <span>{page + 1} / {total}</span>
    <button disabled={page + 1 >= total} onClick={() => setPage(page + 1)}>Next {label}</button>
  </div>;
}

export function DiscoveryResults({ report, op, ...sources }: Sources & { report: Report; op: Operation }) {
  const { comparison, groups, documents, answers, warnings, warning_count, checked } = report;
  const [page, setPage] = useState(0);
  const exact = groups.filter(g => g.kind === 'exact').length;
  const enough = (op === 'duplicates' || op === 'exact') ? checked >= 2 : checked > 0;
  return <>
    <div className="explore-status" role="status">{checked.toLocaleString()} of {sources.files.length.toLocaleString()} checked
      {op === 'ask' && (answers.length ? ' · Best matching passages first' : '')}
      {op === 'summary' && documents.length > 0 && ' · Selected passages and suggested terms'}
      {!!groups.length && (' · ' + exact + ' exact groups · ' + (groups.length - exact) + ' similar groups')}
    </div>
    {warning_count > 0 && <details className="explore-warnings" open={!enough || (op === 'compare' && !comparison)}>
      <summary>{warning_count} {warning_count === 1 ? 'notice' : 'notices'} · Coverage may be incomplete</summary>
      {warnings.map(([i, reason], k) => <p key={k} title={sources.files[i].path}>{sources.files[i].name} — {reason}</p>)}
      {warning_count > warnings.length && <p>Showing the first {warnings.length} notices.</p>}
    </details>}
    {documents.map(doc => <Summary key={doc.file} {...sources} doc={doc} />)}
    {answers.map((citation, i) => <Quote key={i} {...sources} citation={citation} />)}
    {op === 'ask' && enough && !answers.length && <p>No supporting passage found. Try a name, date or phrase from the document.</p>}
    {comparison && <>
      <strong>{comparison.added} added · {comparison.removed} removed · {comparison.changed} changed</strong>
      {comparison.truncated && <p>Showing the first {comparison.changes.length} differences.</p>}
      {!comparison.changes.length && <p>No differences found in the extracted text.</p>}
      {comparison.changes.map(([left, right], i) => {
        const [before, after] = left && right ? highlightPair(left.text, right.text) : [];
        return <div className="diff" key={i}>
          <div>{left && <><b>{right ? 'Before' : 'Removed'}</b><Quote {...sources} citation={left}>{before}</Quote></>}</div>
          <div>{right && <><b>{left ? 'After' : 'Added'}</b><Quote {...sources} citation={right}>{after}</Quote></>}</div>
        </div>;
      })}
    </>}
    {(op === 'duplicates' || op === 'exact') && enough && !groups.length && <p>No duplicate groups found among the files checked.</p>}
    {groups.length > 10 && <Pages page={page} setPage={setPage} total={Math.ceil(groups.length / 10)} label="groups" />}
    {groups.slice(page * 10, page * 10 + 10).map(group =>
      <Copies key={group.kind + group.files[0]} group={group} {...sources} />)}
  </>;
}

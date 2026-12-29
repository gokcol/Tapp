import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ArrowUpCircle, CheckCircle2, ExternalLink, LoaderCircle, RefreshCw, Sparkles, TriangleAlert } from 'lucide-react';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SearchDialog } from './SearchTools';
import type { UpdatePage, useAppUpdates } from './useAppUpdates';

// Kept with the application so reading notes never needs a network connection.
export const releases = [
  {
    version: '2.2.2', title: 'Control where Tapp Find caches document text',
    changes: [
      'Turn off document caching, choose folders and their subfolders, or select a whole disk in Index & OCR.',
      'Use one list for filenames and document text. Exclude specific folders, skip system files or keep only supported documents.',
      'Hybrid and Thorough can still search uncached files directly.',
      'Compact older cached text, see reusable space and set a storage budget up to 8 GiB.',
      'Index and search graphics-heavy PDFs with lower peak memory use.',
    ],
  },
  {
    version: '2.2.1', title: 'Keep Tapp Find up to date',
    changes: [
      'Check for a new version from the toolbar. Store installations check Microsoft Store.',
      'Turn on daily checks to see an update notice while you work. You decide when to install.',
      'Read these release notes any time, even offline.',
    ],
  },
  {
    version: '2.2.0', title: 'Faster searches with less memory',
    changes: [
      'Hybrid starts scanning while the system index looks for matches.',
      'Large text files use less memory. Local searches narrow down multi-word requests sooner.',
      'See the best matches so far during ranked searches and follow live statistics in Index & OCR.',
    ],
  },
  {
    version: '2.1.0', title: 'More control over your index',
    changes: [
      'Click Index in the status bar to see space used, set a limit or refresh folders.',
      'Choose Eco, Balanced or Performance in Index & OCR.',
      'Return to a recent search with the Back and Forward buttons.',
    ],
  },
];

function ReleaseNotes() {
  return <div className="release-notes">
    {releases.map(({ version, title, changes }, index) => {
      const list = <ul>{changes.map(change => <li key={change}>{change}</li>)}</ul>;
      return index === 0 ? <section key={version}><h3>{title}</h3>{list}</section> :
        <details key={version}><summary>{version} · {title}</summary>{list}</details>;
    })}
  </div>;
}

type Props = {
  page: UpdatePage;
  updates: ReturnType<typeof useAppUpdates>;
  onPage: (page: UpdatePage) => void;
  onClose: () => void;
};

export function UpdatesDialog({ page, updates, onPage, onClose }: Props) {
  const { prefs, checking, error, storageError, available } = updates;
  const [linkError, setLinkError] = useState('');
  const store = prefs?.channel === 'store';
  const report = prefs?.report;
  const notes = page === 'whats-new';
  const failure = error || (prefs?.retryAt ? 'The last check failed. Try again when you’re online.' : '');
  const heading = checking ? 'Checking for updates…' : failure ? 'Couldn’t check for updates' :
    report?.available ? (report.version ? 'Tapp Find ' + report.version + ' is available' : 'An update is available') :
      report ? 'Tapp Find is up to date' : 'Check for a newer version';
  const StatusIcon = checking ? LoaderCircle : failure ? TriangleAlert : report?.available ? ArrowUpCircle :
    report ? CheckCircle2 : RefreshCw;
  async function openPage() {
    setLinkError('');
    try {
      await invoke('open_update_page', { version: report?.version ?? null });
      if (available) updates.dismiss();
    } catch (e) { setLinkError(String(e)); }
  }
  return <SearchDialog title="Tapp Find" className="updates-dialog" onClose={onClose}>
    <div className="updates-intro">
      <img src={appIcon} alt="" />
      <div><strong>File &amp; Content Search</strong>
        <small>Version {prefs?.installed ?? releases[0].version}{prefs && (store ? ' · Microsoft Store' : ' · GitHub')}</small>
      </div>
    </div>
    <div className="updates-sections" role="group" aria-label="App information">
      <button aria-pressed={!notes} onClick={() => onPage('updates')}><RefreshCw />Updates</button>
      <button aria-pressed={notes} onClick={() => onPage('whats-new')}><Sparkles />What’s New</button>
    </div>
    <div key={page} className="updates-content">
      {notes ? <ReleaseNotes /> : <>
        <div className="update-status" role="status" aria-live="polite">
          <StatusIcon className={checking ? 'spin' : ''} />
          <div><strong>{heading}</strong>
            {failure && !checking && <p>{failure}</p>}
            {!!prefs?.lastCheck && <small>Last checked {new Date(prefs.lastCheck).toLocaleString()}</small>}
          </div>
        </div>
        {prefs && (report?.available || failure) && <div className="update-links">
          <button className="secondary" onClick={openPage}><ExternalLink />
            {store ? 'Open Microsoft Store' : report?.available ? 'View release on GitHub' : 'View GitHub releases'}
          </button>
          {available && <button onClick={updates.dismiss}>{store ? 'Later' : 'Dismiss this version'}</button>}
        </div>}
        {linkError && <p role="alert">{linkError}</p>}
        <label className="update-auto">
          <input type="checkbox" disabled={!prefs} checked={!!prefs?.automatic}
            onChange={e => updates.automatic(e.currentTarget.checked)} />
          Automatically check for updates
        </label>
        <p className="update-detail">Once a day while Tapp Find is open. {store ?
          'Microsoft Store manages installation.' : 'Only release information is requested. You choose when to download.'}</p>
      </>}
      {storageError && <p role="alert">Couldn’t save update settings. Changes apply to this session only.</p>}
    </div>
    <div className="dialog-actions">
      {!notes && <button className="primary" disabled={checking} onClick={updates.check}>
        Check for Updates
      </button>}
      <span className="spacer" />
      <button className={notes ? 'primary' : 'secondary'} onClick={onClose}>Done</button>
    </div>
  </SearchDialog>;
}

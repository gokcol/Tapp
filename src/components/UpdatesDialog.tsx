import React, { useEffect, useId, useState } from 'react';
import {
  ArrowUpCircle, ArrowUpRight, BookOpen, Check, CheckCircle2, ChevronRight, CirclePlus, Copy, Heart,
  LoaderCircle, RefreshCw, Sparkles, Star, TriangleAlert, Wrench, Zap, type LucideIcon,
} from 'lucide-react';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SearchDialog } from './SearchTools';
import { releases, tutorials } from './appGuides';
import type { UpdatePage, useAppUpdates } from './useAppUpdates';

type Updates = ReturnType<typeof useAppUpdates>;
type Props = { page: UpdatePage; updates: Updates; onClose: () => void };
const titles = { about: 'About Tapp Find', help: 'Help & tutorials', updates: 'Updates', 'whats-new': 'What’s New' };
const groupIcons = { New: CirclePlus, Improved: Zap, Fixed: Wrench };

function Action({ title, detail, icon: Icon, external, run }: {
  title: string; detail: string; icon: LucideIcon; external?: boolean; run: () => void;
}) {
  const id = useId();
  const End = external ? ArrowUpRight : ChevronRight;
  return <button className="info-action" aria-label={title} aria-describedby={id} onClick={run}>
    <span className="info-symbol"><Icon aria-hidden="true" /></span>
    <span><strong>{title}</strong><small id={id}>{detail}</small></span>
    <End aria-hidden="true" />
  </button>;
}

function Feedback({ updates }: { updates: Updates }) {
  const direct = updates.prefs?.channel === 'github';
  return updates.feedback && <Action icon={direct ? Star : Heart} title={updates.feedback}
    detail={direct ? 'Open the project page' : 'Share your experience'} external run={() => updates.link('feedback')} />;
}

function Support({ updates }: { updates: Updates }) {
  return <div className="info-support">
    <button onClick={() => updates.link('support')}>Support <ArrowUpRight aria-hidden="true" /></button>
    <button onClick={() => updates.link('privacy')}>Privacy <ArrowUpRight aria-hidden="true" /></button>
  </div>;
}

function About({ updates, version }: { updates: Updates; version: string }) {
  const [status, setStatus] = useState('');
  const versionId = useId();
  useEffect(() => {
    if (!status) return;
    const timer = window.setTimeout(() => setStatus(''), 2300);
    return () => window.clearTimeout(timer);
  }, [status]);
  async function copy() {
    try {
      await navigator.clipboard.writeText('Tapp Find ' + version);
      setStatus('Copied');
    } catch { setStatus('Could not copy'); }
  }
  return <>
    <header className="about-intro">
      <img src={appIcon} alt="" />
      <div>
        <strong>Tapp Find</strong>
        <p>File search</p>
        <button className="copy-version" aria-label="Copy version" aria-describedby={versionId} title="Copy version" onClick={copy}>
          <span id={versionId}>Version {version}</span>
          {status === 'Copied' ? <Check /> : <Copy />}
          <span role="status">{status}</span>
        </button>
      </div>
    </header>
    <div className="about-actions">
      <Action title="What’s New" detail="Highlights of this version" icon={Sparkles} run={() => updates.open('whats-new')} />
      {updates.updateTitle && <Action title={updates.updateTitle} detail={updates.available ? 'Update available' : updates.updateDetail}
        icon={RefreshCw} external={updates.prefs?.channel === 'apple'} run={() => updates.open('updates')} />}
      <Feedback updates={updates} />
    </div>
    <Support updates={updates} />
  </>;
}

function ReleaseNotes({ updates }: { updates: Updates }) {
  const canCheck = updates.prefs?.channel === 'github' || updates.prefs?.channel === 'store';
  return <div className="release-notes">
    {releases.map(({ version, title, groups }, index) => {
      const list = groups.map(({ kind, items }) => {
        const Icon = groupIcons[kind];
        const highlights = items.flatMap(item => typeof item === 'string' ? [item] :
          item.requiresChecks && !canCheck ? [] : [item.text]);
        if (!highlights.length) return null;
        return <section key={kind}><h4><Icon aria-hidden="true" />{kind}</h4>
          <ul>{highlights.map(item => <li key={item}>{item}</li>)}</ul>
        </section>;
      });
      return index === 0 ? <div key={version} className="current-release">
        <span>Version {version}</span><h3>{title}</h3>{list}
      </div> : <details key={version}><summary>{version} · {title}</summary>{list}</details>;
    })}
    <Feedback updates={updates} />
  </div>;
}

function Help({ updates }: { updates: Updates }) {
  const platform = updates.prefs?.platform ?? (/Mac/.test(navigator.platform) ? 'macos' : /Win/.test(navigator.platform) ? 'windows' : 'linux');
  return <>
    <div className="guide-intro"><BookOpen aria-hidden="true" /><strong>Search with Tapp Find</strong></div>
    {tutorials(platform).map(({ title, steps }, index) => <details key={title} open={index === 0}>
      <summary>{title}</summary>
      <ol>{steps.map(step => <li key={step}>{step}</li>)}</ol>
    </details>)}
    <Support updates={updates} />
  </>;
}

function UpdateStatus({ updates, version }: { updates: Updates; version: string }) {
  const { prefs, checking, error, available } = updates;
  const store = prefs?.channel === 'store';
  if (prefs?.channel === 'apple') return <p>Updates are managed by the Mac App Store.</p>;
  const report = prefs?.report;
  const failure = error || (prefs?.failed ? 'The last check did not finish successfully. Please try again.' : '');
  const heading = checking ? 'Checking for updates…' : failure ? 'Couldn’t check for updates' :
    report?.available ? (report.version ? 'Tapp Find ' + report.version + ' is available' : 'An update is available') :
      report ? 'Tapp Find is up to date' : 'Check for a newer version';
  const Icon = checking ? LoaderCircle : failure ? TriangleAlert : report?.available ? ArrowUpCircle :
    report ? CheckCircle2 : RefreshCw;
  return <>
    <div className="update-status" role="status">
      <Icon className={checking ? 'spin' : ''} aria-hidden="true" />
      <div><strong>{heading}</strong>
        <p>Installed version {version}</p>
        {failure && !checking && <p>{failure}</p>}
        {!!prefs?.lastCheck && <small>Last successful check {new Date(prefs.lastCheck).toLocaleString()}</small>}
      </div>
    </div>
    <div className="update-links">
      <button className="secondary" disabled={checking} onClick={updates.check}>{failure && !checking ? 'Retry' : 'Check again'}</button>
      {prefs?.listing && !checking && <button className={report?.available && !failure ? 'primary' : 'secondary'}
        onClick={() => updates.link('release')}>
        {store ? 'Open Microsoft Store' : report?.available && !failure ? 'View release on GitHub' : 'View GitHub releases'}
        <ArrowUpRight aria-hidden="true" />
      </button>}
      {available && !checking && <button onClick={updates.dismiss}>{store ? 'Later' : 'Dismiss this version'}</button>}
    </div>
    <label className="update-auto">
      <input type="checkbox" disabled={!prefs} checked={!!prefs?.automatic}
        onChange={e => updates.automatic(e.currentTarget.checked)} />
      Automatically check for updates
    </label>
    <p className="update-detail">Once a day while Tapp Find is open. {store ?
      'Microsoft Store manages installation.' : 'Only release information is requested. You choose when to download.'}</p>
  </>;
}

export function UpdatesDialog({ page, updates, onClose }: Props) {
  const version = updates.prefs?.installed ?? releases[0].version;
  return <SearchDialog key={page} title={titles[page]} className={'updates-dialog info-' + page} onClose={onClose}>
    <div className="updates-content">
      {page === 'about' && <About updates={updates} version={version} />}
      {page === 'whats-new' && <ReleaseNotes updates={updates} />}
      {page === 'help' && <Help updates={updates} />}
      {page === 'updates' && <UpdateStatus updates={updates} version={version} />}
      {updates.linkError && <p role="alert">{updates.linkError}</p>}
      {updates.storageError && <p role="alert">Could not save update preferences on this device.</p>}
    </div>
    <div className="dialog-actions">
      <small>{updates.edition}</small>
      <button className="primary" onClick={onClose}>Close</button>
    </div>
  </SearchDialog>;
}

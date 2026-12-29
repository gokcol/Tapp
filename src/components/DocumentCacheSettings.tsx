import React, { useEffect, useId, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { Folder, FolderPlus, HardDrive, RefreshCw, X } from 'lucide-react';
import type { PerformanceSettings } from '../performance';
import { folderTrees, type DocumentCache } from '../documentCache';
import { pathKey } from '../locations.mjs';
import './DocumentCacheSettings.css';

type Props = { indexed: string[]; value: DocumentCache; onChange: (next: DocumentCache) => void; roots: string[] };
type Volume = { path: string; name: string; startup: boolean; external: boolean };

function CacheFolders({ folders, roots, onChange, exclude = false }: {
  folders: string[]; roots: string[]; onChange: (folders: string[]) => void; exclude?: boolean;
}) {
  const addButton = useRef<HTMLButtonElement>(null);
  const [picking, setPicking] = useState(false);
  const [error, setError] = useState('');
  const withCurrent = folderTrees([...folders, ...roots]);
  // Disabling the launcher while the native picker is open drops its focus.
  const restoreFocus = useRef(false);
  React.useLayoutEffect(() => {
    if (!picking && restoreFocus.current) addButton.current?.focus({ preventScroll: true });
    restoreFocus.current = picking;
  }, [picking]);

  async function choose() {
    setError('');
    setPicking(true);
    try {
      const paths = await open({ directory: true, multiple: true, defaultPath: roots[0], title: exclude ? 'Exclude folders from indexing' : 'Choose folders to index' });
      if (paths && addButton.current) {
        const selected = Array.isArray(paths) ? paths : [paths];
        onChange(folderTrees([...folders, ...selected]));
      }
    } catch (e) {
      setError('Could not open the folder picker. ' + String(e));
    } finally {
      setPicking(false);
    }
  }
  return <>
    {folders.length > 0 && <ul className="cache-folders" aria-label={exclude ? 'Excluded folders' : 'Cached folders'}>
      {folders.map(path => <li key={path}>
        <Folder aria-hidden="true" /><bdi>{path}</bdi>
        <button type="button" className="icon-only" aria-label={(exclude ? 'Stop excluding ' : 'Remove cached folder ') + path}
          title={exclude ? 'Stop excluding this folder' : 'Remove from cache selection'} disabled={picking} onClick={e => {
            const row = e.currentTarget.closest('li');
            const next = row?.nextElementSibling ?? row?.previousElementSibling;
            (next?.querySelector('button') ?? addButton.current)?.focus();
            onChange(folders.filter(item => item !== path));
          }}><X aria-hidden="true" /></button>
      </li>)}
    </ul>}
    <div className="cache-actions">
      <button type="button" className="secondary" ref={addButton} disabled={picking} onClick={choose}>
        <FolderPlus aria-hidden="true" />{exclude ? 'Exclude folders…' : 'Add folders…'}
      </button>
      {!exclude && <button type="button" disabled={picking || JSON.stringify(withCurrent) === JSON.stringify(folders)}
        title={roots.join('\n')} onClick={() => {
          setError('');
          onChange(withCurrent);
        }}>Use current folders</button>}
    </div>
    {error && <p role="alert">{error}</p>}
  </>;
}

function CacheDisk({ disk, onChange }: Pick<Props, 'onChange'> & { disk: string }) {
  const [volumes, setVolumes] = useState<Volume[]>();
  const [revision, setRevision] = useState(0);
  // Discover mounted disks only while the user is choosing one.
  useEffect(() => {
    let active = true;
    setVolumes(undefined);
    invoke<{ volumes: Volume[] }>('search_locations', { folders: [] })
      .then(data => { if (active) setVolumes(data?.volumes ?? []); })
      .catch(() => { if (active) setVolumes([]); });
    return () => { active = false; };
  }, [revision]);
  // An empty draft is distinct from the Unix root volume.
  const selected = disk ? volumes?.find(v => pathKey(v.path) === pathKey(disk)) : undefined;
  return <div className="cache-disk">
    <HardDrive aria-hidden="true" />
    <select aria-label="Cache disk" value={selected?.path ?? disk} disabled={!volumes?.length}
      onChange={e => onChange({ mode: 'disk', disk: e.target.value })}>
      <option value="" disabled>{!volumes ? 'Checking disks…' : !volumes.length ? 'No disks available' : 'Choose a disk…'}</option>
      {disk && !selected && <option value={disk} disabled>{volumes ? 'Unavailable' : 'Checking'} · {disk}</option>}
      {volumes?.map(v => <option key={v.path} value={v.path}>
        {v.startup ? 'Startup disk · ' : v.external ? 'External · ' : ''}{v.name}{v.name !== v.path && ' (' + v.path + ')'}
      </option>)}
    </select>
    <button type="button" className="icon-only" title="Refresh disks" aria-label="Refresh disks"
      disabled={!volumes} onClick={() => setRevision(n => n + 1)}><RefreshCw aria-hidden="true" /></button>
  </div>;
}

const modes = [['off', 'Disabled'], ['folders', 'Selected folders'], ['disk', 'Whole disk']] as const;

export function DocumentCacheSettings({ value, onChange, roots, indexed }: Props) {
  const id = useId();
  const folders = useRef<string[]>(indexed);
  const disk = useRef('');
  function chooseMode(mode: DocumentCache['mode']) {
    // Keep inactive selections only for the lifetime of this settings draft.
    if (value.mode === 'folders') folders.current = value.folders;
    if (value.mode === 'disk') disk.current = value.disk;
    if (mode === 'folders') onChange({ mode, folders: folders.current });
    else if (mode === 'disk') onChange({ mode, disk: disk.current });
    else onChange({ mode });
  }

  return <section className="document-cache" aria-labelledby={id}>
    <strong id={id}>Document cache</strong>
    <div role="radiogroup" className="cache-modes" aria-labelledby={id} aria-describedby={id + '-help'}>
      {modes.map(([mode, label]) => <label key={mode} data-selected={value.mode === mode}>
        <input type="radio" name={id} aria-label={label} value={mode} checked={value.mode === mode}
          onChange={() => chooseMode(mode)} />{label}
      </label>)}
    </div>
    <p id={id + '-help'}>{value.mode === 'off'
      ? 'Hybrid and Thorough read documents directly. Local can still search filenames and properties.'
      : value.mode === 'folders'
        ? 'Apply to index filenames, properties and document text in these folders and all their subfolders. This list is independent of your current search.'
        : 'Cache text only on the chosen disk during content searches. Background caching stays within enabled Local index folders. Choosing a disk does not start a full scan.'}</p>
    {value.mode === 'folders' && <CacheFolders folders={value.folders} roots={roots} onChange={folders => onChange({ mode: 'folders', folders })} />}
    {value.mode === 'disk' && <CacheDisk disk={value.disk} onChange={onChange} />}
    {value.mode !== 'off' && <p>Cached paths, text and search vectors are stored unencrypted on this device.</p>}
  </section>;
}

export function CacheExclusions({ options, roots, onChange }: {
  options: PerformanceSettings; roots: string[]; onChange: (next: PerformanceSettings) => void;
}) {
  return <section className="document-cache" aria-label="Cache exclusions">
    <strong>Cache exclusions</strong>
    <p>Skip these folders and their subfolders in both the filename index and document cache. Hybrid and Thorough can still search the original files.</p>
    <CacheFolders exclude folders={options.excluded_paths} roots={roots}
      onChange={excluded_paths => onChange({ ...options, excluded_paths })} />
    <label className="live-setting">Skip system files and folders
      <input type="checkbox" aria-label="Skip system files and folders" checked={options.exclude_system}
        onChange={e => onChange({ ...options, exclude_system: e.target.checked })} />
    </label>
    <label className="live-setting">Supported documents only
      <input type="checkbox" aria-label="Supported documents only" checked={options.documents_only}
        onChange={e => onChange({ ...options, documents_only: e.target.checked })} />
    </label>
    <p>System exclusions skip common OS directories, trash and files such as .DS_Store and Thumbs.db. The documents filter keeps folders and supported formats such as PDF, Word and text.</p>
  </section>;
}

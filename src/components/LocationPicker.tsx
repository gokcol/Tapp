import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Check, ChevronDown, Download, FileText, FolderOpen, HardDrive, History, House,
  Layers, Monitor, Star, Usb, FolderPlus, Plus, Folders, X, type LucideIcon,
} from 'lucide-react';
import { usePopup } from './usePopup';
import type { FolderControls } from './FolderLocations';
import { FOLDER_LIMIT, folderName, pathKey, uniqueFolders } from '../locations.mjs';

type Locations = {
  home: string | null;
  documents: string | null;
  downloads: string | null;
  desktop: string | null;
  available: string[];
  volumes: { path: string; name: string; external: boolean; startup: boolean }[];
};

type Choice = { label: string; detail: string; icon: LucideIcon; paths: string[] };
type Section = { title: string; items: Choice[] };

function sections(data: Locations): Section[] {
  const computer: Choice[] = [];
  const disks: Choice[] = [];
  const folders: Choice[] = [];
  const local: string[] = [], external: string[] = [];
  for (const { path, name, startup, external: portable } of data.volumes) {
    (portable ? external : local).push(path);
    if (startup) {
      computer.push({ label: 'Startup disk', detail: name, icon: HardDrive, paths: [path] });
    } else {
      disks.push({ label: name, detail: path, icon: portable ? Usb : HardDrive, paths: [path] });
    }
  }
  const all = [...local, ...external];
  if (all.length) computer.push({
    label: 'Entire computer', detail: external.length ? 'Internal + external' : 'All mounted disks',
    icon: Monitor, paths: all,
  });
  if (local.length) computer.push({
    label: 'All local disks', detail: 'Internal only', icon: Layers, paths: local,
  });
  if (external.length) computer.push({
    label: 'External drives', detail: String(external.length) + ' connected', icon: Usb, paths: external,
  });
  for (const [path, label, icon] of [
    [data.home, 'Home', House], [data.documents, 'Documents', FileText],
    [data.downloads, 'Downloads', Download], [data.desktop, 'Desktop', Monitor],
  ] as const) {
    if (path) folders.push({ label, icon, paths: [path], detail: path });
  }
  return [
    { title: 'Folders', items: folders },
    { title: 'Computer', items: computer },
    { title: 'Volumes', items: disks },
  ].filter(section => section.items.length);
}

function FavoriteButton({ path, controls }: { path: string; controls: FolderControls }) {
  const active = controls.favorites.some(p => pathKey(p) === pathKey(path));
  const full = !active && controls.favorites.length >= FOLDER_LIMIT;
  return <button className="icon-only favorite-toggle" aria-pressed={active} disabled={full}
    title={active ? 'Remove from favorites' : full ? '10 favorites saved' : 'Add to favorites'}
    aria-label={(active ? 'Unfavorite ' : 'Favorite ') + path} onClick={() => controls.onFavorite(path)}>
    <Star />
  </button>;
}

export function FolderChips({ controls }: { controls: FolderControls }) {
  const { roots, onSelect } = controls;
  if (roots.length < 2) return null;
  const names = roots.map(folderName);
  const seen = new Set<string>();
  const duplicates = new Set<string>();
  for (const name of names) {
    if (seen.has(name)) duplicates.add(name);
    seen.add(name);
  }
  return <div role="group" aria-label="Selected search folders" className="folder-chips">
    {roots.map((path, index) => <div className="folder-chip" key={path} title={path}>
      <FavoriteButton path={path} controls={controls} />
      <span dir="rtl"><bdi>{duplicates.has(names[index]) ? path : names[index]}</bdi></span>
      <button className="icon-only" title="Remove from search" aria-label={'Remove search folder ' + path}
        onClick={() => onSelect(roots.filter(root => root !== path))}><X /></button>
    </div>)}
  </div>;
}

export function LocationPicker({ controls }: { controls: FolderControls }) {
  const { roots, favorites, recent, onChoose, onSelect, onFavorite, onAdd, onAddFavorite, onClearRecent } = controls;
  const { open, close, wrapper, toggle, panel } = usePopup();
  const [locations, setLocations] = useState<Locations | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<Choice | null>(null);
  useEffect(() => {
    if (!open) return;
    let active = true;
    setLocations(null);
    setFailed(false);
    invoke<Locations>('search_locations', { folders: uniqueFolders([...favorites, ...recent]) })
      .then(data => { if (active) data ? setLocations(data) : setFailed(true); })
      .catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [open, favorites, recent]);

  const groups = open && locations ? sections(locations) : [];
  const matches = (item: Choice) => item.paths.length === roots.length &&
    item.paths.every((path, i) => pathKey(path) === pathKey(roots[i]));
  const selected = chosen && matches(chosen) ? chosen : null;
  const Icon = selected?.icon ?? FolderOpen;
  const label = selected?.label ?? (roots.length > 1 ? roots.length + ' folders' : roots.length ? folderName(roots[0]) : 'Choose a folder');

  function choose(paths: string[], item: Choice | null = null) {
    close();
    setChosen(item);
    onSelect(paths);
  }
  const available = new Set(locations?.available.map(pathKey));
  const usable = (path: string) => !locations || available.has(pathKey(path));
  const selectedPaths = new Set(roots.map(pathKey));
  function row(item: Choice, favorite = false) {
    const path = item.paths[0];
    const single = item.paths.length === 1;
    const missing = single && (favorite || item.icon === History) && !usable(path);
    const current = single ? selectedPaths.has(pathKey(path)) : matches(item);
    return <div className="picker-row" key={item.label + path} role="presentation">
      <button role="menuitem" tabIndex={-1} title={item.paths.join('\n')} disabled={missing}
        aria-current={current || undefined} onClick={() => choose(item.paths, item)}>
        <item.icon /><span>{item.label}</span>
        {item.detail !== item.label && <small dir="rtl"><bdi>{missing ? 'Unavailable' : item.detail}</bdi></small>}
        {current && <Check />}
      </button>
      {single && !current && !missing && <button role="menuitem" tabIndex={-1} className="icon-only"
        title="Add to current search folders" aria-label={'Also search ' + path}
        onClick={() => choose([...roots, path])}><Plus /></button>}
      {favorite && <button role="menuitem" tabIndex={-1} className="icon-only" title="Remove from favorites"
        aria-label={'Remove favorite ' + path} onClick={() => { close(); onFavorite(path); }}><X /></button>}
    </div>;
  }
  return <>
    <div className="location-picker" ref={wrapper}>
      <button className="scope" title={roots.join('\n')} aria-haspopup="menu" {...toggle}>
        <Icon /><strong>{label}</strong><ChevronDown />
      </button>
      {open && <div className="location-menu" role="menu" aria-label="Search location" {...panel}>
        <button role="menuitem" tabIndex={-1} className="location-browse"
          onClick={() => { close(); onChoose(); }}><FolderOpen />Choose folders…</button>
        <button role="menuitem" tabIndex={-1} onClick={() => { close(); onAdd(); }}><FolderPlus />Add another folder…</button>
        <div role="group" aria-label="Favorites">
          <div className="location-heading">Favorites · {favorites.length}/{FOLDER_LIMIT}</div>
          {favorites.map(path => row({ label: folderName(path), paths: [path], detail: path, icon: Star }, true))}
          <button role="menuitem" tabIndex={-1} disabled={favorites.length >= FOLDER_LIMIT}
            onClick={() => { close(); onAddFavorite(); }}><Plus />Add favorite…</button>
          {favorites.length > 1 && <button role="menuitem" tabIndex={-1} disabled={!favorites.every(usable)}
            onClick={() => choose(favorites)}><Folders />Use all favorites</button>}
        </div>
        {!!recent.length && <div role="group" aria-label="Recent folders">
          <div className="location-heading">Recent folders
            <button role="menuitem" tabIndex={-1} onClick={() => { close(); onClearRecent(); }}>Clear</button>
          </div>
          {recent.map(path => row({ label: folderName(path), paths: [path], detail: path, icon: History }))}
        </div>}
        {!locations && <p role="presentation">{failed ? 'Couldn’t load locations. Choose a folder above.' : 'Checking locations…'}</p>}
        {groups.map(({ title, items }) => <div role="group" key={title} aria-label={title}>
          <div className="location-heading" aria-hidden="true">{title}</div>
          {items.map(item => row(item))}
        </div>)}
      </div>}
    </div>
    {roots.length === 1 && <FavoriteButton path={roots[0]} controls={controls} />}
    <button className="icon-only add-root" aria-label="Add another folder…" title="Add another folder…" onClick={onAdd}><Plus /></button>
  </>;
}

import React, { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  Check, ChevronDown, Download, FileText, FolderOpen, HardDrive, History, House,
  Layers, Monitor, Star, Usb, type LucideIcon,
} from 'lucide-react';
import { folderName, pathKey, uniqueFolders } from '../locations.mjs';

type Props = {
  roots: string[];
  favorites: string[];
  recent: string[];
  onChoose: () => void;
  onSelect: (paths: string[]) => void;
};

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

function sections(data: Locations, favorites: string[], recent: string[]): Section[] {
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
  const available = new Set(data.available.map(pathKey));
  const shortcuts = (paths: string[], icon: LucideIcon) => paths
    .filter(path => available.has(pathKey(path)))
    .map(path => ({ label: folderName(path), detail: path, icon, paths: [path] }));
  return [
    { title: 'Computer', items: computer },
    { title: 'Volumes', items: disks },
    { title: 'Folders', items: folders },
    { title: 'Favorites', items: shortcuts(favorites, Star) },
    { title: 'Recent', items: shortcuts(recent, History) },
  ].filter(section => section.items.length);
}

export function LocationPicker({ roots, favorites, recent, onChoose, onSelect }: Props) {
  const [open, setOpen] = useState(false);
  const [locations, setLocations] = useState<Locations | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<Choice | null>(null);
  const picker = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const startAtEnd = useRef(false);
  const id = useId();

  useEffect(() => {
    if (!open) return;
    let active = true;
    // Recheck every time so unplugged drives and missing folders aren't offered.
    invoke<Locations>('search_locations', { folders: uniqueFolders([...favorites, ...recent]) })
      .then(data => { if (active) data ? setLocations(data) : setFailed(true); })
      .catch(() => { if (active) setFailed(true); });
    function dismiss(event: Event) {
      if (!picker.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener('pointerdown', dismiss);
    document.addEventListener('focusin', dismiss);
    return () => {
      active = false;
      document.removeEventListener('pointerdown', dismiss);
      document.removeEventListener('focusin', dismiss);
    };
  }, [open, favorites, recent]);

  useLayoutEffect(() => {
    if (open) menu.current?.querySelector('button')?.focus();
  }, [open]);

  useLayoutEffect(() => {
    if (open && locations && startAtEnd.current) {
      const buttons = menu.current?.querySelectorAll('button');
      buttons?.[buttons.length - 1]?.focus();
      startAtEnd.current = false;
    }
  }, [open, locations]);

  function show(last = false) {
    startAtEnd.current = last;
    setFailed(false);
    setLocations(null);
    setOpen(true);
  }

  function close() {
    setOpen(false);
    trigger.current?.focus();
  }

  function navigate(event: React.KeyboardEvent) {
    startAtEnd.current = false;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const buttons = Array.from(menu.current!.querySelectorAll('button'));
    const current = buttons.findIndex(button => button === document.activeElement);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 :
      event.key === 'ArrowDown' ? (current + 1) % buttons.length :
      current <= 0 ? buttons.length - 1 : current - 1;
    buttons[next].focus();
  }

  const groups = open && locations ? sections(locations, favorites, recent) : [];
  const matches = (item: Choice) => item.paths.length === roots.length &&
    item.paths.every((path, i) => pathKey(path) === pathKey(roots[i]));
  const selected = chosen && matches(chosen) ? chosen : null;
  const choices = groups.flatMap(group => group.items);
  const current = choices.find(item => item.label === selected?.label && matches(item)) ?? choices.find(matches);
  const Icon = selected?.icon ?? FolderOpen;
  const label = selected?.label ?? (roots.length ? folderName(roots[0]) : 'Choose a folder');

  return <div className="location-picker" ref={picker}>
    <button className="scope" ref={trigger} title={roots.join('\n')}
      aria-haspopup="menu" aria-controls={open ? id : undefined} aria-expanded={open}
      onClick={() => open ? close() : show()} onKeyDown={event => {
        if (open) navigate(event);
        else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault();
          show(event.key === 'ArrowUp');
        }
      }}>
      <Icon /><strong>{label}</strong>
      {!selected && roots.length > 1 && <span>+{roots.length - 1}</span>}
      <ChevronDown />
    </button>
    {open && <div id={id} className="location-menu" ref={menu} role="menu" aria-label="Search location"
      onKeyDown={navigate}>
      <button role="menuitem" tabIndex={-1} className="location-browse"
        onClick={() => { close(); onChoose(); }}><FolderOpen />Choose folders…</button>
      {!locations && <p role="presentation">{failed ? 'Couldn’t load locations. Choose a folder above.' : 'Checking locations…'}</p>}
      {groups.map(({ title, items }) => <div role="group" key={title} aria-label={title}>
        <div className="location-heading" aria-hidden="true">{title}</div>
        {items.map(item => <button key={item.label + item.paths[0]} role="menuitem" tabIndex={-1}
          title={item.paths.join('\n')} aria-current={current === item || undefined}
          onClick={() => { close(); setChosen(item); onSelect(item.paths); }}>
          <item.icon /><span>{item.label}</span>
          {item.detail !== item.label && <small dir="rtl"><bdi>{item.detail}</bdi></small>}
          {current === item && <Check />}
        </button>)}
      </div>)}
    </div>}
  </div>;
}

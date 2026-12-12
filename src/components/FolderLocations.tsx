import React from 'react';
import { Folder, FolderPlus, Star, X, Clock3, Home, ChevronDown, Plus, FolderOpen, Folders } from 'lucide-react';
import { FOLDER_LIMIT, folderName, pathKey } from '../locations.mjs';

export type FolderControls = {
  roots: string[]; favorites: string[]; recent: string[];
  onChoose: () => void; onAdd: () => void; onAddFavorite: () => void;
  onSelect: (paths: string[]) => void; onFavorite: (path: string) => void;
  onClearRecent: () => void; onHome: () => void;
};

export function SidebarGroup({ name, action, children }: {
  name: string; action?: React.ReactNode; children: React.ReactNode;
}) {
  const [expanded, setExpanded] = React.useState(true);
  return <section className="sidebar-group" aria-label={name}>
    <div className="section-label">
      <button aria-expanded={expanded} onClick={() => setExpanded(!expanded)}><ChevronDown />{name}</button>
      {action}
    </div>
    {expanded && children}
  </section>;
}

export function FolderLocations({ roots, favorites, recent, onChoose, onAdd, onAddFavorite, onSelect, onFavorite, onClearRecent, onHome, children }: React.PropsWithChildren<FolderControls>) {
  const favorite = (path: string) => favorites.some(p => pathKey(p) === pathKey(path));
  const atLimit = favorites.length >= FOLDER_LIMIT;
  function shortcuts(paths: string[], starred: boolean) {
    const Icon = starred ? Star : Clock3;
    return paths.map(path => {
      const name = folderName(path);
      const selected = roots.some(root => pathKey(root) === pathKey(path));
      const duplicate = paths.some(other => other !== path && folderName(other) === name);
      return <div className="location shortcut" key={path}>
        <button title={path} aria-current={selected ? 'location' : undefined} onClick={() => onSelect([path])}>
          <Icon /><span>{name}{duplicate && <small dir="auto">{path}</small>}</span>
        </button>
        {!selected && <button className="icon-only hover-action" title="Add to current search folders"
          aria-label={'Also search ' + path} onClick={() => onSelect([...roots, path])}><Plus /></button>}
        {starred && <button className="icon-only hover-action" aria-label={'Remove favorite ' + path}
          title="Remove from favorites" onClick={() => onFavorite(path)}><X /></button>}
      </div>;
    });
  }

  return <div className="folder-locations">
    <SidebarGroup name="Search folders" action={<button className="icon-only" aria-label="Use home folder" title="Use home folder" onClick={onHome}><Home /></button>}>
      {roots.map(path => <div className="location current-location" key={path}>
        <button className="folder-title" title={path} onClick={onChoose}>
          <Folder /><span>{folderName(path)}<small><bdi>{path}</bdi></small></span>
        </button>
        <button className={'icon-only' + (favorite(path) ? ' is-favorite' : '')}
          aria-label={(favorite(path) ? 'Unfavorite ' : 'Favorite ') + path}
          title={favorite(path) ? 'Remove from favorites' : atLimit ? '10 favorites saved' : 'Add to favorites'}
          aria-pressed={favorite(path)} disabled={!favorite(path) && atLimit}
          onClick={() => onFavorite(path)}><Star /></button>
        {roots.length > 1 && <button className="icon-only" title="Remove from search" aria-label={'Remove search folder ' + path}
          onClick={() => onSelect(roots.filter(p => p !== path))}><X /></button>}
      </div>)}
      <div className="folder-tools">
        <button onClick={onChoose}><FolderOpen />Choose folder…</button>
        <button title="Add another folder…" aria-label="Add another folder…" className="icon-only" onClick={onAdd}><FolderPlus /></button>
      </div>
    </SidebarGroup>

    <SidebarGroup name="Favorites" action={<span className="favorite-count">{favorites.length}/{FOLDER_LIMIT}</span>}>
      {shortcuts(favorites, true)}
      <button className="side-action" disabled={atLimit} onClick={onAddFavorite}><Plus />Add favorite…</button>
      {favorites.length > 1 && <button className="side-action" onClick={() => onSelect(favorites)}><Folders />Use all favorites</button>}
    </SidebarGroup>

    {children}

    <SidebarGroup name="Recent folders" action={recent.length > 0 && <button onClick={onClearRecent}>Clear</button>}>
      {!recent.length && <p className="sidebar-hint">Folders you search appear here.</p>}
      {shortcuts(recent, false)}
    </SidebarGroup>
  </div>;
}

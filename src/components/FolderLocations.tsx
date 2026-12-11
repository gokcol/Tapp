import React from 'react';
import { Folder, FolderPlus, Star, X, Clock, Home } from 'lucide-react';
import { FOLDER_LIMIT, folderName, pathKey } from '../locations.mjs';

type Props = {
  roots: string[]; favorites: string[]; recent: string[];
  onChoose: () => void; onAdd: () => void; onAddFavorite: () => void;
  onSelect: (paths: string[]) => void; onFavorite: (path: string) => void;
  onClearRecent: () => void; onHome: () => void;
};

export function FolderLocations({ roots, favorites, recent, onChoose, onAdd, onAddFavorite, onSelect, onFavorite, onClearRecent, onHome }: Props) {
  const favorite = (path: string) => favorites.some(p => pathKey(p) === pathKey(path));
  return <div className="folder-locations">
    <div className="section-label">SEARCH IN</div>
    <div className="folder-tools">
      <button onClick={onChoose}><Folder />Choose folder…</button>
      <button aria-label="Use home folder" title="Use home folder" onClick={onHome}><Home /></button>
    </div>
    <div aria-label="Search folders">
      {roots.map(path => <div className="location current-location" key={path}>
        <span className="folder-title" title={path}><Folder /><span>{folderName(path)}</span></span>
        <button className={favorite(path) ? 'is-favorite' : ''}
          aria-label={`${favorite(path) ? 'Unfavorite' : 'Favorite'} ${path}`}
          title={favorite(path) ? 'Remove from favorites' : 'Add to favorites'}
          aria-pressed={favorite(path)} disabled={!favorite(path) && favorites.length >= FOLDER_LIMIT}
          onClick={() => onFavorite(path)}><Star /></button>
        {roots.length > 1 && <button aria-label={`Remove search folder ${path}`} onClick={() => onSelect(roots.filter(p => p !== path))}><X /></button>}
      </div>)}
    </div>
    <button className="subtle" onClick={onAdd}><FolderPlus />Add another folder…</button>

    <div className="section-label">FAVORITES <span>{favorites.length}/{FOLDER_LIMIT}</span></div>
    {!favorites.length && <p className="sidebar-hint">Star a folder for quick access.</p>}
    {favorites.map(path => <div className="location" key={path}>
      <button title={path} onClick={() => onSelect([path])}><Star /><span>{folderName(path)}</span></button>
      <button aria-label={`Remove favorite ${path}`} onClick={() => onFavorite(path)}><X /></button>
    </div>)}
    <button className="subtle" disabled={favorites.length >= FOLDER_LIMIT} onClick={onAddFavorite}><FolderPlus />Add favorite…</button>
    {favorites.length > 1 && <button className="subtle" onClick={() => onSelect(favorites)}>Use all favorites</button>}

    <div className="section-label">RECENT FOLDERS {recent.length > 0 && <button onClick={onClearRecent}>Clear</button>}</div>
    {!recent.length && <p className="sidebar-hint">Your last 10 folders appear here.</p>}
    {recent.map(path => <div className="location" key={path}>
      <button title={path} onClick={() => onSelect([path])}><Clock /><span>{folderName(path)}</span></button>
    </div>)}
  </div>;
}

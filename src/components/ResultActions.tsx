import React from 'react';
import { ExternalLink, FolderOpen, Copy, Search, Star, ListMinus } from 'lucide-react';

export type FileRow = { name: string; path: string; extension: string; kind: string; size: number; modified: number; created: number | null; accessed: number | null };
export type FileActions = {
  onOpen: (path: string) => Promise<void>;
  onReveal: (path: string) => Promise<void>;
  onCopy: (text: string) => Promise<void>;
  onUseFolder: (file: FileRow) => void;
  onFavoriteFolder: (file: FileRow) => void;
  onRemove: (file: FileRow) => void;
  revealLabel: string;
};

export function ResultActions({ file, actions }: { file: FileRow; actions: FileActions }) {
  return <div className="file-actions">
    <button onClick={() => actions.onOpen(file.path)}><ExternalLink />Open</button>
    <button onClick={() => actions.onReveal(file.path)}><FolderOpen />{actions.revealLabel}</button>
    <button onClick={() => actions.onCopy(file.path)}><Copy />Copy path</button>
    <button onClick={() => actions.onCopy(file.name)}><Copy />Copy name</button>
    <button onClick={() => actions.onUseFolder(file)}><Search />Use as search folder</button>
    <button onClick={() => actions.onFavoriteFolder(file)}><Star />Favorite folder</button>
    <button onClick={() => actions.onRemove(file)}><ListMinus />Remove from results</button>
  </div>;
}

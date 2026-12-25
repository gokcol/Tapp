import React from 'react';
import {
  Copy, ExternalLink, File, FileArchive, FileAudio2, FileCode2, FileImage, FileSpreadsheet,
  Presentation, FileText, FileVideo2, Folder, FolderOpen, Link2, ListMinus, Search, Star,
} from 'lucide-react';

export type MatchPreview = { before: string; hit: string; after: string; location: string };
export type FileRow = {
  name: string; path: string; extension: string; kind: string; size: number;
  modified: number; created: number | null; accessed: number | null;
  previews?: MatchPreview[]; match_count?: number; similarity?: number; similar_text?: boolean;
};
export type FileActions = {
  onOpen: (path: string) => Promise<void>;
  onReveal: (path: string) => Promise<void>;
  onCopy: (text: string) => Promise<void>;
  onUseFolder: (file: FileRow) => void;
  onFavoriteFolder: (file: FileRow) => void;
  onRemove: (file: FileRow) => void;
  revealLabel: string;
};

export function fileSize(bytes: number) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  let level = 0;
  while (bytes >= 1000 && level < units.length - 1) {
    bytes /= 1000;
    level++;
  }
  return `${level ? bytes.toFixed(1) : bytes} ${units[level]}`;
}

function iconFor(file: FileRow) {
  if (file.kind === 'folder') return [Folder, 'folder'] as const;
  if (file.kind === 'symlink') return [Link2, 'link'] as const;
  const ext = file.extension.toLowerCase();
  if (ext === 'pdf') return [FileText, 'pdf'] as const;
  if (/^(png|jpe?g|webp|heic|tiff?|gif|svg|bmp|avif|raw)$/.test(ext)) return [FileImage, 'picture'] as const;
  if (/^(csv|tsv|xlsx?|xlsm|ods|numbers)$/.test(ext)) return [FileSpreadsheet, 'sheet'] as const;
  if (/^(pptx?|ppsx?|odp)$/.test(ext)) return [Presentation, 'text'] as const;
  if (/^(txt|rtf|md|markdown|docx?|odt|pages|epub|eml|msg|log|rst)$/.test(ext)) return [FileText, 'text'] as const;
  if (/^(zip|rar|tar|gz|7z|bz2|xz)$/.test(ext)) return [FileArchive, 'archive'] as const;
  if (/^(mp3|wav|ogg|flac|m4a|aac)$/.test(ext)) return [FileAudio2, 'media'] as const;
  if (/^(mp4|mov|m4v|avi|webm|mkv)$/.test(ext)) return [FileVideo2, 'media'] as const;
  if (/^(html?|css|jsx?|tsx?|json|rs|go|py|java|xml|sh|cpp|c|h)$/.test(ext)) return [FileCode2, 'code'] as const;
  return [File, 'plain'] as const;
}

export function FileIcon({ file }: { file: FileRow }) {
  const [Icon, color] = iconFor(file);
  return <span className={`file-icon file-${color}`} aria-hidden="true"><Icon /></span>;
}

type ActionProps = { file: FileRow; actions: FileActions; group?: 'primary' | 'secondary' };

export function ResultActions({ file, actions, group }: ActionProps) {
  const item = group ? {} : { role: 'menuitem', tabIndex: -1 };
  return <div className={`file-actions file-actions-${group || 'all'}`}>
    {group !== 'secondary' && <>
      <button {...item} onClick={() => actions.onOpen(file.path)}><ExternalLink />Open</button>
      <button {...item} onClick={() => actions.onReveal(file.path)}><FolderOpen />{actions.revealLabel}</button>
    </>}
    {group !== 'primary' && <>
      <button {...item} onClick={() => actions.onCopy(file.path)}><Copy />Copy path</button>
      <button {...item} onClick={() => actions.onCopy(file.name)}><Copy />Copy name</button>
      <button {...item} onClick={() => actions.onUseFolder(file)}><Search />Use as search folder</button>
      <button {...item} onClick={() => actions.onFavoriteFolder(file)}><Star />Favorite folder</button>
      <button {...item} title="Hide this result without changing the file" onClick={() => actions.onRemove(file)}><ListMinus />Remove from results</button>
    </>}
  </div>;
}

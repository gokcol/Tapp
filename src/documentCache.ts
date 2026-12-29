import { pathKey, uniqueFolders } from './locations.mjs';

export type DocumentCache = { mode: 'off' } | { mode: 'folders'; folders: string[] } | { mode: 'disk'; disk: string };
export const CACHE_KEY = 'tapp-document-cache';

export function readDocumentCache(indexed: string[]): DocumentCache {
  try {
    const saved = localStorage.getItem(CACHE_KEY);
    // Older versions cached only in folders opted into the local index.
    if (saved === null && indexed.length) return { mode: 'folders', folders: indexed };
    const value = JSON.parse(saved ?? 'null');
    if (value?.mode === 'folders') {
      const folders = uniqueFolders(value.folders);
      if (folders.length) return { mode: 'folders', folders };
    }
    if (value?.mode === 'disk' && typeof value.disk === 'string' && value.disk.trim()) {
      return { mode: 'disk', disk: value.disk };
    }
  } catch { /* Never broaden a damaged selection. */ }
  return { mode: 'off' };
}

export function sameCache(a: DocumentCache, b: DocumentCache) {
  return JSON.stringify(a) === JSON.stringify(b);
}

function under(path: string, parent: string) {
  const separator = /^[a-z]:|^\\\\/i.test(parent) ? '\\' : '/';
  return path === parent || path.startsWith(parent === '/' ? '/' : parent + separator);
}

// Local snapshots store the original folder spelling. Windows path aliases
// can overlap a cache for Hybrid reads without resolving to a Local snapshot.
function snapshotKey(path: string) {
  return /^[a-z]:[\\/]|^\\\\/i.test(path)
    ? path.replaceAll('/', '\\').replace(/\\+$/, '')
    : pathKey(path);
}

export function localIndexCovers(folders: string[], roots: string[], excluded: string[]) {
  return roots.length > 0 && roots.every(root => {
    const key = snapshotKey(root);
    return folders.some(folder => under(key, snapshotKey(folder))) &&
      !excluded.some(folder => under(pathKey(root), pathKey(folder)));
  });
}

// An explicitly selected parent already covers every descendant.
export function folderTrees(paths: string[]) {
  const folders: string[] = uniqueFolders(paths);
  return folders.filter(path => !folders.some(other => path !== other && under(pathKey(path), pathKey(other))));
}

// This is only an early-out for disjoint searches. The backend checks
// every path, including mounted disks nested inside a search root.
export function cacheOverlaps(cache: DocumentCache, roots: string[]) {
  if (cache.mode === 'off') return false;
  const choices = cache.mode === 'folders' ? cache.folders : [cache.disk];
  return roots.some(root => choices.some(path => {
    const a = pathKey(root), b = pathKey(path);
    return under(a, b) || under(b, a);
  }));
}

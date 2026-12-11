export const FOLDER_LIMIT = 10;

export function pathKey(path) {
  // Windows paths are case insensitive; Unix paths are not. Keep the original
  // spelling for display and IPC, including UNC shares and volume roots.
  return /^[a-z]:[\\/]|^\\\\/i.test(path)
    ? path.replaceAll('/', '\\').replace(/\\+$/, '').toLowerCase()
    : path.replace(/\/+$/, '') || '/';
}

export function uniqueFolders(paths, limit = Infinity) {
  if (!Array.isArray(paths)) return [];
  const seen = new Set();
  return paths.filter(path => {
    if (typeof path !== 'string' || !path.trim()) return false;
    const key = pathKey(path);
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  }).slice(0, limit);
}

export function readFolders(key, limit = FOLDER_LIMIT) {
  try { return uniqueFolders(JSON.parse(localStorage.getItem(key) || '[]'), limit); }
  catch { return []; }
}

export function folderName(path) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) || path;
}

export function containingFolder(path) {
  const index = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  if (index === 0) return path[0];
  if (index === 2 && path[1] === ':') return path.slice(0, 3);
  return index > 0 ? path.slice(0, index) : path;
}

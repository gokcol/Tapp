import { uniqueFolders } from './locations.mjs';
import type { DocumentCache } from './documentCache';

export const PERFORMANCE_KEY = 'tapp-performance';
export const presets = {
  Eco: { workers: 1, cache_mib: 2, idle: true, continuous: false, live: 800 },
  Balanced: { workers: 2, cache_mib: 4, idle: false, continuous: false, live: 400 },
  Performance: { workers: 4, cache_mib: 8, idle: false, continuous: true, live: 200 },
};
export const defaults = {
  excluded_paths: [] as string[], exclude_system: false, documents_only: false,
  ...presets.Balanced, storage_mib: 512, folders: '', patterns: '', live: 0, model: 'auto', statistics: false,
};
export type PerformanceSettings = typeof defaults;
export const limits = {
  workers: [1, 2, 4], cache_mib: [2, 4, 8, 16], storage_mib: [128, 256, 512, 1024, 2048, 4096, 8192],
  live: [0, 200, 400, 800],
};
export type Preset = keyof typeof presets;
export const presetNames = Object.keys(presets) as Preset[];
export function currentPreset(options: PerformanceSettings) {
  return presetNames.find(name => {
    const p = presets[name];
    return p.workers === options.workers && p.cache_mib === options.cache_mib && p.idle === options.idle &&
      p.continuous === options.continuous && (!options.live || p.live === options.live);
  });
}
export function applyPreset(options: PerformanceSettings, name: Preset): PerformanceSettings {
  return { ...options, ...presets[name], live: options.live ? presets[name].live : 0 };
}
export function readPerformance(): PerformanceSettings {
  const result = { ...defaults };
  try {
    const saved = JSON.parse(localStorage.getItem(PERFORMANCE_KEY) || '{}');
    for (const key of Object.keys(limits) as (keyof typeof limits)[]) {
      if (limits[key].includes(saved[key])) result[key] = saved[key];
    }
    for (const key of ['folders', 'patterns'] as const) {
      if (typeof saved[key] === 'string') result[key] = saved[key];
    }
    if (saved.model === 'compact' || saved.model === 'precision') result.model = saved.model;
    result.idle = saved.idle === true;
    result.continuous = !result.idle && saved.continuous === true;
    result.statistics = saved.statistics === true;
    result.excluded_paths = uniqueFolders(saved.excluded_paths);
    result.exclude_system = saved.exclude_system === true;
    result.documents_only = saved.documents_only === true;
  } catch { /* Keep live search off on malformed settings. */ }
  return result;
}

export function exclusionsChanged(a: PerformanceSettings, b: PerformanceSettings) {
  return a.folders !== b.folders || a.patterns !== b.patterns ||
    a.exclude_system !== b.exclude_system || a.documents_only !== b.documents_only ||
    JSON.stringify(a.excluded_paths) !== JSON.stringify(b.excluded_paths);
}

export function resourceOptions(settings: PerformanceSettings, cache?: DocumentCache) {
  const { live: _live, model: _model, statistics: _statistics, continuous,
    exclude_system, documents_only, excluded_paths, ...policy } = settings;
  const custom = Object.keys(policy).some(k => policy[k as keyof typeof policy] !== defaults[k as keyof typeof policy]);
  if (!cache && !continuous && !custom && !exclude_system && !documents_only && !excluded_paths.length) return {};
  return { policy: {
    ...policy, ...(continuous && { continuous }), ...(cache && { document_cache: cache }),
    ...(exclude_system && { exclude_system }), ...(documents_only && { documents_only }),
    ...(excluded_paths.length && { excluded_paths }),
  } };
}

export const PERFORMANCE_KEY = 'tapp-performance';
export const defaults = {
  workers: 2, cache_mib: 4, storage_mib: 512, idle: false, folders: '', patterns: '', live: 0, model: 'auto',
};
export type PerformanceSettings = typeof defaults;
export const limits = {
  workers: [1, 2, 4], cache_mib: [2, 4, 8, 16], storage_mib: [128, 256, 512, 1024, 2048, 4096],
  live: [0, 200, 400, 800],
};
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
  } catch { /* Keep live search off on malformed settings. */ }
  return result;
}

export function resourceOptions(settings: PerformanceSettings) {
  const { live: _live, model: _model, ...policy } = settings;
  return Object.keys(policy).some(k => policy[k as keyof typeof policy] !== defaults[k as keyof typeof policy])
    ? { policy } : {};
}

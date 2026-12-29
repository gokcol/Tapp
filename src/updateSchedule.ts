export const UPDATE_KEY = 'tapp-app-updates';
export type UpdateInfo = { installed: string, channel: 'github' | 'store' };
export type UpdateReport = UpdateInfo & { available: boolean, version: string | null };
export type UpdatePreferences = UpdateInfo & {
  automatic: boolean, lastCheck: number, retryAt: number, report: UpdateReport | null,
  dismissed: string | null, seenNotes: string | null,
};

const minute = 60_000;
const day = 24 * 60 * minute;
const firstRetry = 30 * minute;
const laterRetry = 4 * 60 * minute;

function version(value: unknown): value is string {
  return typeof value === 'string' && /^\d{1,10}(?:\.\d{1,10}){2,3}$/.test(value);
}

function timestamp(value: unknown): number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 8.64e15 ? value : 0;
}

// Project onto an explicit set of fields. Links, notes and errors never belong in the cache.
function cleanReport(info: UpdateInfo, report?: UpdateReport): UpdateReport | null {
  if (report?.channel !== info.channel || report.installed !== info.installed ||
      typeof report.available !== 'boolean') return null;
  if (report.available && info.channel === 'github') {
    if (!version(report.version)) return null;
  } else if (report.version !== null) return null;
  return { installed: info.installed, channel: info.channel, available: report.available, version: report.version };
}

function noticeKey(report: UpdateReport | null) {
  return report?.available ? report.version ?? 'store' : null;
}

export function readUpdates(raw: string | null, info: UpdateInfo): UpdatePreferences {
  const prefs: UpdatePreferences = {
    installed: info.installed, channel: info.channel, automatic: false, lastCheck: 0, retryAt: 0,
    report: null, dismissed: null, seenNotes: null,
  };
  if (!raw) return prefs;
  try {
    const saved = JSON.parse(raw);
    prefs.automatic = saved?.automatic === true;
    if (version(saved?.seenNotes)) prefs.seenNotes = saved.seenNotes;
    if (saved?.installed !== info.installed || saved.channel !== info.channel) return prefs;
    prefs.retryAt = timestamp(saved.retryAt);
    const report = cleanReport(info, saved.report);
    const lastCheck = timestamp(saved.lastCheck);
    if (report && lastCheck) {
      prefs.report = report;
      prefs.lastCheck = lastCheck;
      if (saved.dismissed === noticeKey(report)) prefs.dismissed = saved.dismissed;
    }
  } catch { /* A malformed preference must never enable automatic checks. */ }
  return prefs;
}

// Milliseconds until the next automatic check. A clock correction must not stall checks indefinitely.
export function nextCheckDelay(prefs: UpdatePreferences, now = Date.now()): number | null {
  if (!prefs.automatic) return null;
  if (prefs.retryAt) {
    const remaining = prefs.retryAt - now;
    return remaining > laterRetry ? 0 : Math.max(0, remaining);
  }
  if (!prefs.lastCheck || now < prefs.lastCheck) return 0;
  return Math.max(0, day - (now - prefs.lastCheck));
}

export function checkFailed(prefs: UpdatePreferences, now = Date.now()): UpdatePreferences {
  return { ...prefs, retryAt: now + (prefs.retryAt ? laterRetry : firstRetry) };
}

export function checkSucceeded(prefs: UpdatePreferences, result: UpdateReport, now = Date.now()): UpdatePreferences {
  const report = cleanReport(prefs, result);
  if (!report) return checkFailed(prefs, now);
  // The Store reports availability without a version. A dismissal covers only that check.
  const dismissed = report.version === prefs.dismissed ? prefs.dismissed : null;
  return { ...prefs, lastCheck: now, retryAt: 0, report, dismissed };
}

export function hasUpdateNotice(prefs: UpdatePreferences) {
  return prefs.automatic && !!prefs.report?.available && prefs.dismissed !== noticeKey(prefs.report);
}

export function dismissUpdate(prefs: UpdatePreferences): UpdatePreferences {
  return { ...prefs, dismissed: noticeKey(prefs.report) };
}

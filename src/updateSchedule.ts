export const UPDATE_KEY = 'tapp-app-updates';
export type UpdateInfo = {
  installed: string;
  channel: 'github' | 'store' | 'apple';
  platform: 'macos' | 'windows' | 'linux';
  listing: boolean;
};
export type UpdateReport = Pick<UpdateInfo, 'installed' | 'channel'> & { available: boolean, version: string | null };
export type UpdatePreferences = UpdateInfo & {
  automatic: boolean, lastCheck: number, lastAttempt: number, failed: boolean, report: UpdateReport | null,
  dismissed: string | null, seenNotes: string | null,
};

const day = 86_400_000;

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
    ...info, automatic: false, lastCheck: 0, lastAttempt: 0, failed: false,
    report: null, dismissed: null, seenNotes: null,
  };
  if (!raw) return prefs;
  try {
    const saved = JSON.parse(raw);
    if (version(saved?.seenNotes)) prefs.seenNotes = saved.seenNotes;
    if (info.channel === 'apple' || saved?.channel !== info.channel) return prefs;
    prefs.automatic = saved.automatic === true;
    // Never check twice on the same day just because the app was upgraded.
    // Older copies recorded a retry deadline at least 30 minutes after failure.
    const legacyFailure = timestamp(saved.retryAt);
    prefs.lastAttempt = Math.max(timestamp(saved.lastAttempt), timestamp(saved.lastCheck), legacyFailure - 30 * 60_000);
    if (saved.installed !== info.installed) return prefs;
    prefs.failed = saved.failed === true || !!legacyFailure;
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

export function nextCheckDelay(prefs: UpdatePreferences, now = Date.now()): number | null {
  if (!prefs.automatic || prefs.channel === 'apple') return null;
  if (!prefs.lastAttempt) return 0;
  return Math.max(0, day - Math.max(0, now - prefs.lastAttempt));
}

export function checkFailed(prefs: UpdatePreferences, now = Date.now()): UpdatePreferences {
  return { ...prefs, lastAttempt: now, failed: true };
}

export function checkSucceeded(prefs: UpdatePreferences, result: UpdateReport, now = Date.now()): UpdatePreferences {
  const report = cleanReport(prefs, result);
  if (!report) return checkFailed(prefs, now);
  // The Store reports availability without a version. A dismissal covers only that check.
  const dismissed = report.version === prefs.dismissed ? prefs.dismissed : null;
  return { ...prefs, lastCheck: now, lastAttempt: now, failed: false, report, dismissed };
}

export function hasUpdateNotice(prefs: UpdatePreferences) {
  return prefs.automatic && !!prefs.report?.available && prefs.dismissed !== noticeKey(prefs.report);
}

export function dismissUpdate(prefs: UpdatePreferences): UpdatePreferences {
  return { ...prefs, dismissed: noticeKey(prefs.report) };
}

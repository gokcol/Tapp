import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  UPDATE_KEY, checkFailed, checkSucceeded, dismissUpdate, hasUpdateNotice, nextCheckDelay,
  readUpdates, type UpdateInfo, type UpdatePreferences, type UpdateReport,
} from '../updateSchedule';

export type UpdatePage = 'about' | 'help' | 'updates' | 'whats-new';
export type AppLink = 'support' | 'privacy' | 'feedback' | 'release';

export function useAppUpdates(page: UpdatePage | 'blocked' | null, show: (page: UpdatePage) => void, settings: () => void) {
  const [prefs, setPrefs] = useState<UpdatePreferences>();
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState('');
  const [linkError, setLinkError] = useState('');
  const [storageError, setStorageError] = useState(false);
  const current = useRef<UpdatePreferences>(undefined);
  const pending = useRef(false);

  // Merge asynchronously completed checks with the latest opt-in and dismissal.
  const save = useCallback((next: UpdatePreferences) => {
    current.current = next;
    setPrefs(next);
    try {
      localStorage.setItem(UPDATE_KEY, JSON.stringify(next));
      setStorageError(false);
      return true;
    } catch { setStorageError(true); return false; }
  }, []);
  const identify = useCallback((info: UpdateInfo) => {
    if (current.current) return;
    let raw = null;
    try { raw = localStorage.getItem(UPDATE_KEY); } catch { setStorageError(true); }
    current.current = readUpdates(raw, info);
    setPrefs(current.current);
  }, []);
  const check = useCallback(async (automatic = false) => {
    if (pending.current || current.current?.channel === 'apple') return;
    pending.current = true;
    setChecking(true);
    setError('');
    setLinkError('');
    try {
      if (!current.current) identify(await invoke<UpdateInfo>('update_info'));
      const info = current.current!;
      if (info.channel === 'apple') return;
      // Record the attempt before sending. Quitting mid-request or losing
      // connectivity must not start a new automatic request on every launch.
      if (!save(checkFailed(info)) && automatic) return;
      const result = await invoke<UpdateReport>('check_for_updates');
      const next = checkSucceeded(current.current!, result);
      if (next.failed) throw Error('Unexpected update response. Try again later.');
      save(next);
    } catch (e) {
      if (current.current) save(checkFailed(current.current));
      setError(String(e));
    } finally {
      setChecking(false);
      pending.current = false;
    }
  }, [save, identify]);

  useEffect(() => {
    let stopped = false;
    // Local identification only. Reading notes and Help never starts a check.
    invoke<UpdateInfo>('update_info').then(info => {
      if (!stopped) identify(info);
    }).catch(e => { if (!stopped && !current.current) setError(String(e)); });
    return () => { stopped = true; };
  }, [identify]);

  useEffect(() => {
    if (!prefs?.automatic || checking || storageError) return;
    let timer: number;
    function schedule() {
      window.clearTimeout(timer);
      const delay = current.current && nextCheckDelay(current.current);
      if (delay == null) return;
      timer = window.setTimeout(() => {
        if (current.current && nextCheckDelay(current.current) === 0) void check(true);
        else schedule();
      }, delay);
    }
    schedule();
    window.addEventListener('focus', schedule);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('focus', schedule);
    };
  }, [prefs, checking, storageError, check]);

  useEffect(() => {
    const latest = current.current;
    if (page === 'whats-new' && latest && latest.seenNotes !== latest.installed) {
      save({ ...latest, seenNotes: latest.installed });
    }
  }, [page, prefs, save]);

  async function link(target: AppLink) {
    const info = current.current;
    if ((target === 'feedback' || target === 'release') && !info?.listing) return;
    setLinkError('');
    try {
      if (target === 'release') {
        await invoke('open_update_page', { version: info?.failed ? null : info?.report?.version ?? null });
        if (current.current && hasUpdateNotice(current.current)) save(dismissUpdate(current.current));
      } else {
        await invoke('open_app_link', { target });
      }
    } catch (e) { setLinkError(String(e)); }
  }

  function open(next: UpdatePage) {
    if (page === 'blocked') return;
    setLinkError('');
    if (next === 'updates' && current.current?.channel === 'apple') {
      void link('release');
      return;
    }
    show(next);
    if (next === 'updates') void check();
  }

  // Menu commands use the same routing as toolbar and About actions. Never
  // replace an editor, confirmation, or settings draft with an information view.
  const menu = useRef({ page, open, settings });
  menu.current = { page, open, settings };
  useEffect(() => {
    if (!/Mac/.test(navigator.platform)) return;
    const unlisten = listen<string>('app-updates', ({ payload }) => {
      const action = menu.current;
      if (action.page === 'blocked') return;
      if (payload === 'settings') action.settings();
      if (payload === 'check-updates') action.open('updates');
      if (payload === 'about' || payload === 'help' || payload === 'whats-new') action.open(payload);
    });
    return () => { void unlisten.then(remove => remove()); };
  }, []);

  const apple = prefs?.channel === 'apple';
  const store = prefs?.channel === 'store';
  const available = !!prefs && hasUpdateNotice(prefs);
  return {
    prefs, error, linkError, storageError, checking, available, open, link,
    check: () => void check(),
    unread: !!prefs && prefs.installed !== prefs.seenNotes,
    edition: !prefs ? 'Tapp Find' : apple ? 'Mac App Store' : store ? 'Microsoft Store' : 'Direct download',
    updateTitle: apple ? (prefs.listing ? 'Open Mac App Store' : '') : prefs || error ? 'Check for Updates…' : '',
    updateDetail: !prefs ? 'Identify this installation' : apple ? 'Updates are managed by the App Store' :
      store ? 'Check through Microsoft Store' : 'Check GitHub releases',
    feedback: !prefs?.listing ? '' : apple ? 'Rate on the Mac App Store' : store ? 'Rate on Microsoft Store' : 'Star on GitHub',
    automatic: (value: boolean) => current.current && !apple && save({ ...current.current, automatic: value }),
    dismiss: () => current.current && save(dismissUpdate(current.current)),
  };
}

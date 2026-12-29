import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  UPDATE_KEY, checkFailed, checkSucceeded, dismissUpdate, hasUpdateNotice, nextCheckDelay,
  readUpdates, type UpdateInfo, type UpdatePreferences, type UpdateReport,
} from '../updateSchedule';

export type UpdatePage = 'updates' | 'whats-new';

export function useAppUpdates(page: UpdatePage | 'blocked' | null, show: (page: UpdatePage) => void) {
  const [prefs, setPrefs] = useState<UpdatePreferences>();
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState('');
  const [storageError, setStorageError] = useState(false);
  const current = useRef<UpdatePreferences>(undefined);
  const pending = useRef(false);

  // Commit changes immediately, including when a request finishes after the
  // dialog was closed. Always merge with the latest opt-in and notice state.
  const save = useCallback((next: UpdatePreferences) => {
    current.current = next;
    setPrefs(next);
    try {
      localStorage.setItem(UPDATE_KEY, JSON.stringify(next));
      setStorageError(false);
    } catch { setStorageError(true); }
  }, []);
  const identify = useCallback((info: UpdateInfo) => {
    if (current.current) return;
    let raw = null;
    try { raw = localStorage.getItem(UPDATE_KEY); } catch { setStorageError(true); }
    current.current = readUpdates(raw, info);
    setPrefs(current.current);
  }, []);
  const check = useCallback(async () => {
    if (pending.current) return;
    pending.current = true;
    setChecking(true);
    setError('');
    try {
      // A temporary identity failure must not send a Store user to GitHub.
      if (!current.current) identify(await invoke<UpdateInfo>('update_info'));
      const result = await invoke<UpdateReport>('check_for_updates');
      const next = checkSucceeded(current.current!, result);
      if (next.retryAt) throw Error('Unexpected update response. Try again later.');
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
    // This is local package identification only, even when checks are off.
    invoke<UpdateInfo>('update_info').then(info => {
      if (!stopped) identify(info);
    }).catch(e => { if (!stopped && !current.current) setError(String(e)); });
    return () => { stopped = true; };
  }, [identify]);

  useEffect(() => {
    if (!prefs?.automatic || checking) return;
    let timer: number;
    function schedule() {
      window.clearTimeout(timer);
      const delay = current.current && nextCheckDelay(current.current);
      if (delay == null) return;
      timer = window.setTimeout(() => {
        if (current.current && nextCheckDelay(current.current) === 0) void check();
        else schedule();
      }, delay);
    }
    schedule();
    // Re-evaluate wall time on wake without polling for the rest of the day.
    window.addEventListener('focus', schedule);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('focus', schedule);
    };
  }, [prefs, checking, check]);

  useEffect(() => {
    if (page === 'whats-new' && prefs && prefs.seenNotes !== prefs.installed) {
      save({ ...prefs, seenNotes: prefs.installed });
    }
  }, [page, prefs, save]);

  const menu = useRef({ page, show });
  menu.current = { page, show };
  useEffect(() => {
    if (!/Mac/.test(navigator.platform)) return;
    const unlisten = listen<string>('app-updates', ({ payload }) => {
      if (menu.current.page === 'blocked') return;
      if (payload === 'whats-new') menu.current.show('whats-new');
      if (payload === 'check-updates') {
        menu.current.show('updates');
        void check();
      }
    });
    return () => { void unlisten.then(remove => remove()); };
  }, [check]);

  const available = !!prefs && hasUpdateNotice(prefs);
  const unread = !!prefs && prefs.installed !== prefs.seenNotes;
  return {
    prefs, error, storageError, checking, check, available, unread,
    open: () => show(unread && !available ? 'whats-new' : 'updates'),
    automatic: (value: boolean) => current.current && save({ ...current.current, automatic: value }),
    dismiss: () => current.current && save(dismissUpdate(current.current)),
  };
}

import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { indexStorage } from '../indexStorage';
import { fileSize } from './ResultActions';

export type IndexState = {
  bytes: number; reusable_bytes: number; interrupted: string[]; ready: string[]; running: boolean; paused: boolean;
  waiting: boolean; watching: number; error: string;
};
export function indexHealth() {
  return invoke<IndexState>('index_status', { brief: true });
}

// Refresh while work is pending. An idle, manual index has no timer.
export function IndexHealth({ folders, budget, suspended, onOpen }: {
  folders: string[]; budget: number; suspended: boolean; onOpen: () => void;
}) {
  const [state, setState] = useState<IndexState>();
  useEffect(() => {
    if (suspended) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    let pending = false;
    async function refresh() {
      clearTimeout(timer);
      if (document.visibilityState === 'hidden' || pending) return;
      pending = true;
      try {
        const next = await indexHealth();
        if (!active || !next) return;
        setState(next);
        if (next.running || next.watching) timer = setTimeout(refresh, next.running ? 1500 : 30000);
      } catch { if (active) setState(undefined); }
      finally { pending = false; }
    }
    refresh();
    document.addEventListener('visibilitychange', refresh);
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [folders, suspended]);
  if (!state || (!folders.length && !state.bytes)) return null;
  const { used, budget: limit, ratio, description } = indexStorage(state.bytes ?? 0, budget, state.reusable_bytes);
  const ready = folders.every(p => state.ready?.includes(p) && !state.interrupted?.includes(p));
  const label = state.error ? 'Check index' : state.paused ? 'Index paused' : state.waiting ? 'Index waiting' :
    state.running ? 'Index updating' : !folders.length ? 'Stored index' : ready ? 'Index ready' : 'Check index';
  return <button className="index-health" data-warning={label === 'Check index' || ratio >= .9} aria-haspopup="dialog"
    onClick={e => { e.currentTarget.focus({ preventScroll: true }); onOpen(); }}
    title={description + '\n' + (state.error || 'Manage index storage, refresh or clear cached data')}>
    {label} · {used} / {limit}
  </button>;
}

export type Metrics = { ms: number; scanned: number; reused: number };
// Keep sampling entirely outside the result renderer. Short searches finish
// before the first tick. Never enqueue requests while a sample is in flight.
export function LiveStatistics({ pending, preset }: {
  pending: React.RefObject<{ scanned: number } | null>; preset: string;
}) {
  const [sample, setSample] = useState<{ seconds: number; scanned: number; memory?: number }>();
  useEffect(() => {
    const start = performance.now();
    let active = true;
    async function update() {
      if (!active || !pending.current) return;
      if (document.visibilityState !== 'hidden') {
        const memory = await invoke<number | null>('process_memory').catch(() => null);
        if (!active || !pending.current) return;
        setSample({ seconds: Math.floor((performance.now() - start) / 1000),
          scanned: pending.current.scanned, memory: memory ?? undefined });
      }
      timer = setTimeout(update, 1000);
    }
    let timer = setTimeout(update, 1000);
    return () => { active = false; clearTimeout(timer); };
  }, [pending]);
  if (!sample) return null;
  return <div className="search-statistics" title="Native memory excludes the web view.">
    {sample.seconds}s · {sample.scanned.toLocaleString()} checked
    {sample.memory && ' · ' + fileSize(sample.memory) + ' native memory'} · {preset}
  </div>;
}

export function SearchStatistics({ metrics }: { metrics: Metrics }) {
  const [memory, setMemory] = useState<number>();
  useEffect(() => {
    let active = true;
    setMemory(undefined);
    invoke<number | null>('process_memory').then(bytes => {
      if (active && bytes) setMemory(bytes);
    }).catch(() => {});
    return () => { active = false; };
  }, [metrics]);
  return <div className="search-statistics" title="Search duration and entries checked. Native memory excludes the web view.">
    {metrics.ms.toLocaleString()} ms · {metrics.scanned.toLocaleString()} checked · {metrics.reused.toLocaleString()} reused
    {memory && ' · ' + fileSize(memory) + ' native memory'}
  </div>;
}

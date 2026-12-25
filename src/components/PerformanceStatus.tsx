import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { fileSize } from './ResultActions';

export type IndexState = {
  interrupted: string[]; ready: string[]; running: boolean; paused: boolean;
  waiting: boolean; watching: number; error: string;
};
export function indexHealth() {
  return invoke<IndexState>('index_status', { brief: true });
}

// Refresh while work is pending. An idle, manual index has no timer.
export function IndexHealth({ roots, onOpen }: { roots: string[]; onOpen: () => void }) {
  const [state, setState] = useState<IndexState>();
  useEffect(() => {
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
  }, [roots]);
  if (!state) return null;
  const ready = roots.every(p => state.ready?.includes(p) && !state.interrupted?.includes(p));
  const label = state.error ? 'Check index' : state.paused ? 'Index paused' : state.waiting ? 'Index waiting' :
    state.running ? 'Index updating' : ready ? 'Index ready' : 'Check index';
  return <button className="index-health" data-warning={label === 'Check index'} onClick={onOpen}
    title={state.error || 'View index details and settings'}>{label}</button>;
}

export type Metrics = { ms: number; scanned: number; reused: number };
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

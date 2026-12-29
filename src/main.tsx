import React from 'react';
import { createRoot } from 'react-dom/client';
import { setTheme } from '@tauri-apps/api/app';
import './style.css';
import './locations.css';
import './rules.css';
import './results.css';
import './toolbar.css';
import './appearance.css';
import './updates.css';
import './discovery.css';
import { AppLayout } from './components/AppLayout';

createRoot(document.getElementById('root')!).render(
  <AppLayout onTheme={theme => {
    // Keep native window chrome in step with the workspace where supported.
    setTheme(theme === 'system' ? null : theme).catch(() => {});
  }} />
);

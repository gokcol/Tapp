import React from 'react';
import { createRoot } from 'react-dom/client';
import './style.css';
import './locations.css';
import './rules.css';
import './results.css';
import { AppLayout } from './components/AppLayout';

createRoot(document.getElementById('root')!).render(<AppLayout />);

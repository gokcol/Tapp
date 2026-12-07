import React from 'react';
import { createRoot } from 'react-dom/client';
import './style.css';
import { AppLayout } from './components/AppLayout';

createRoot(document.getElementById('root')!).render(<AppLayout />);

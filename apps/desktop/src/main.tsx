import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BarApp } from './bar/BarApp';
import './styles.css';

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <BarApp />
    </StrictMode>,
  );
}

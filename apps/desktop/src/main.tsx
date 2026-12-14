import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BarApp } from './bar/BarApp';
import { frontendErrorReporter } from './ipc/log';
import './styles.css';

frontendErrorReporter.installGlobalHandlers();

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <BarApp />
    </StrictMode>,
  );
}

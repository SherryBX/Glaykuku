import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

function SettingsBootstrapApp() {
  return (
    <main style={{ padding: 24, fontFamily: 'Segoe UI, sans-serif' }}>
      <h1>Glaykuku Settings</h1>
    </main>
  );
}

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <SettingsBootstrapApp />
    </StrictMode>,
  );
}

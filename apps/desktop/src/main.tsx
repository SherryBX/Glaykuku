import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './styles.css';

function BarBootstrapApp() {
  return (
    <main className="gk-placeholder-stage">
      <div className="gk-placeholder-bar">Glaykuku</div>
    </main>
  );
}

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <BarBootstrapApp />
    </StrictMode>,
  );
}

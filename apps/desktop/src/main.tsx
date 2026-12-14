import { StrictMode, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { pingBackend } from './ipc/client';
import './styles.css';

function BarBootstrapApp() {
  const [status, setStatus] = useState('Glaykuku');

  useEffect(() => {
    let active = true;
    void pingBackend('glaykuku')
      .then((reply) => {
        if (active && reply.startsWith('pong')) {
          setStatus('Glaykuku');
        }
      })
      .catch(() => {
        // Running in plain web preview without Tauri runtime.
      });
    return () => {
      active = false;
    };
  }, []);

  return (
    <main className="gk-placeholder-stage">
      <div className="gk-placeholder-bar">{status}</div>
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

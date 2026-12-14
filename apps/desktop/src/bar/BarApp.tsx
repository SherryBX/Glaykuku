import { useEffect, useRef } from 'react';
import { useT } from '../i18n';
import { pingBackend } from '../ipc/client';
import { SearchInput } from './SearchInput';
import { useBarLifecycle } from './useBarLifecycle';

export function BarApp() {
  const t = useT();
  const inputRef = useRef<HTMLInputElement | null>(null);

  useBarLifecycle(inputRef);

  useEffect(() => {
    void pingBackend('glaykuku').catch(() => {
      // Running in non-Tauri preview/test environment.
    });
  }, []);

  return (
    <main className="gk-stage" aria-label={t('bar.ariaLabel')}>
      <div className="gk-bar">
        <SearchInput inputRef={inputRef} />
      </div>
    </main>
  );
}

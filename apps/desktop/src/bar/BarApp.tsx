import { useEffect } from 'react';
import { useT } from '../i18n';
import { pingBackend } from '../ipc/client';
import { SearchInput } from './SearchInput';

export function BarApp() {
  const t = useT();

  useEffect(() => {
    void pingBackend('glaykuku').catch(() => {
      // Running in non-Tauri preview/test environment.
    });
  }, []);

  return (
    <main className="gk-stage" aria-label={t('bar.ariaLabel')}>
      <div className="gk-bar">
        <SearchInput />
      </div>
    </main>
  );
}

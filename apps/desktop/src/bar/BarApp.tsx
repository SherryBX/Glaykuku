import { useEffect, useRef } from 'react';
import { pingBackend } from '../ipc/client';
import { BarShell } from './BarShell';
import { SearchInput } from './SearchInput';
import { useBarLifecycle } from './useBarLifecycle';

export function BarApp() {
  const inputRef = useRef<HTMLInputElement | null>(null);

  useBarLifecycle(inputRef);

  useEffect(() => {
    void pingBackend('glaykuku').catch(() => {
      // Running in non-Tauri preview/test environment.
    });
  }, []);

  return (
    <BarShell>
      <SearchInput inputRef={inputRef} />
    </BarShell>
  );
}

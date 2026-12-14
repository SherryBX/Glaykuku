import { useEffect, useRef } from 'react';
import { notifyBarReady } from '../ipc/client';
import { BarShell } from './BarShell';
import { SearchIcon } from './SearchIcon';
import { SearchInput } from './SearchInput';
import { useBarLifecycle } from './useBarLifecycle';

export function BarApp() {
  const inputRef = useRef<HTMLInputElement | null>(null);

  useBarLifecycle(inputRef);

  useEffect(() => {
    const rafId = window.requestAnimationFrame(() => {
      void notifyBarReady().catch(() => {
        // Running in non-Tauri preview/test environment.
      });
    });
    return () => {
      window.cancelAnimationFrame(rafId);
    };
  }, []);

  return (
    <BarShell leftSlot={<SearchIcon />}>
      <SearchInput inputRef={inputRef} />
    </BarShell>
  );
}

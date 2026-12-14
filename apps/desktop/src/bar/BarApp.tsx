import { useEffect, useRef } from 'react';
import { notifyBarReady } from '../ipc/client';
import { Avatar } from './Avatar';
import { BarShell } from './BarShell';
import { SearchIcon } from './SearchIcon';
import { SearchInput } from './SearchInput';
import { useBarLifecycle } from './useBarLifecycle';

export interface BarAppProps {
  avatarSrc?: string | null;
  avatarSrc2x?: string | null;
  displayName?: string;
}

export function BarApp({ avatarSrc, avatarSrc2x, displayName }: BarAppProps = {}) {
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
    <BarShell
      leftSlot={<SearchIcon />}
      rightSlot={
        <Avatar
          src={avatarSrc ?? null}
          src2x={avatarSrc2x ?? null}
          {...(displayName !== undefined ? { displayName } : {})}
        />
      }
    >
      <SearchInput inputRef={inputRef} />
    </BarShell>
  );
}

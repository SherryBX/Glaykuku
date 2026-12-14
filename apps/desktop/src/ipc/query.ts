import { useEffect } from 'react';
import { events, runQuery } from './client';
import { useBarStore } from '../state/barStore';

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/**
 * Dispatches a non-IME query update with monotonic `seq`.
 * Empty input clears state immediately without emitting a backend IPC call.
 */
export function dispatchSearchQuery(text: string): number {
  const seq = useBarStore.getState().beginQuery(text);
  if (text.trim().length === 0) {
    return seq;
  }
  if (typeof performance !== 'undefined' && typeof performance.mark === 'function') {
    performance.mark(`gk:query-start:${String(seq)}`);
  }
  if (isTauriRuntime()) {
    void runQuery(text, seq).catch(() => {
      // Surface graceful empty completion if backend is unavailable.
      useBarStore.getState().applyQueryResults({ seq, items: [], done: true });
    });
  }
  return seq;
}

/**
 * Subscribes to backend `query-results` events, discarding stale `seq` frames and preserving
 * the selected item ID across slow-provider incremental merges.
 */
export function useQueryPipeline(): void {
  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    let unlisten: (() => void) | null = null;

    const setup = async () => {
      const stop = await events.queryResults.listen((event) => {
        if (signal.aborted) {
          return;
        }
        const applied = useBarStore.getState().applyQueryResults(event.payload);
        if (
          applied &&
          typeof performance !== 'undefined' &&
          typeof performance.mark === 'function' &&
          typeof window !== 'undefined' &&
          typeof window.requestAnimationFrame === 'function'
        ) {
          const seq = event.payload.seq;
          window.requestAnimationFrame(() => {
            performance.mark(`gk:query-rendered:${String(seq)}`);
          });
        }
      });
      if (signal.aborted) {
        stop();
        return;
      }
      unlisten = stop;
    };

    void setup().catch(() => {
      // Non-Tauri environment fallback.
    });

    return () => {
      controller.abort();
      unlisten?.();
    };
  }, []);
}

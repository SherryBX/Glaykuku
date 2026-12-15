import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { SearchResultItem } from '../ipc/client';
import { dispatchSearchQuery } from '../ipc/query';
import { useBarStore } from '../state/barStore';

function makeItem(id: string, title: string): SearchResultItem {
  return {
    id,
    providerId: id.split(':')[0] ?? 'mock',
    title,
    subtitle: '应用',
    score: 0.9,
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  };
}

describe('M03-10 frontend query pipeline & stale-seq discard', () => {
  beforeEach(() => {
    useBarStore.setState({
      query: '',
      seq: 0,
      lastResultSeq: 0,
      results: [],
      selectedId: null,
      selectedIndex: 0,
      loading: false,
      hint: null,
      errorMessage: null,
      displayMode: 'inline',
      flyoutOpen: false,
      flyoutActionIndex: 0,
      confirmDangerousKey: null,
      detachedView: null,
    });
  });

  it('discards stale and out-of-order seq events while rendering only latest seq', () => {
    const seq1 = useBarStore.getState().beginQuery('v');
    const seq2 = useBarStore.getState().beginQuery('vs');
    const seq3 = useBarStore.getState().beginQuery('vsc');
    expect(seq3).toBeGreaterThan(seq2);
    expect(seq2).toBeGreaterThan(seq1);

    // Out-of-order seq=1 arrives late -> MUST be discarded
    const appliedStale = useBarStore.getState().applyQueryResults({
      seq: seq1,
      items: [makeItem('mock:old', 'Stale Result')],
      done: true,
    });
    expect(appliedStale).toBe(false);
    expect(useBarStore.getState().results).toEqual([]);

    // Latest seq=3 first frame arrives
    const appliedLatest = useBarStore.getState().applyQueryResults({
      seq: seq3,
      items: [makeItem('mock:vscode', 'Visual Studio Code')],
      done: false,
    });
    expect(appliedLatest).toBe(true);
    expect(useBarStore.getState().loading).toBe(true);
    expect(useBarStore.getState().results.map((r) => r.id)).toEqual(['mock:vscode']);

    // Stale seq=2 arrives afterwards -> MUST NOT overwrite seq=3
    const appliedSeq2 = useBarStore.getState().applyQueryResults({
      seq: seq2,
      items: [makeItem('mock:vs', 'Visual Studio')],
      done: true,
    });
    expect(appliedSeq2).toBe(false);
    expect(useBarStore.getState().results.map((r) => r.id)).toEqual(['mock:vscode']);
  });

  it('preserves user selectedId across incremental slow-provider merges', () => {
    const seq = useBarStore.getState().beginQuery('code');
    useBarStore.getState().applyQueryResults({
      seq,
      items: [makeItem('mock:a', 'Alpha Code'), makeItem('mock:b', 'Beta Code')],
      done: false,
    });
    // User presses ArrowDown to select 'mock:b'
    useBarStore.getState().stepSelection(1);
    expect(useBarStore.getState().selectedId).toBe('mock:b');
    expect(useBarStore.getState().selectedIndex).toBe(1);

    // Slow provider inserts 'files:top' at index 0 -> selection MUST stay on 'mock:b' (now index 2)
    useBarStore.getState().applyQueryResults({
      seq,
      items: [
        makeItem('files:top', 'Top File'),
        makeItem('mock:a', 'Alpha Code'),
        makeItem('mock:b', 'Beta Code'),
      ],
      done: true,
    });
    expect(useBarStore.getState().selectedId).toBe('mock:b');
    expect(useBarStore.getState().selectedIndex).toBe(2);
    expect(useBarStore.getState().loading).toBe(false);
  });

  it('snaps selection back to #1 on a new keystroke seq without flashing loading immediately', () => {
    const seq1 = useBarStore.getState().beginQuery('c');
    expect(useBarStore.getState().loading).toBe(false);
    useBarStore.getState().applyQueryResults({
      seq: seq1,
      items: [makeItem('apps:calc', '计算器'), makeItem('apps:chrome', 'Chrome')],
      done: true,
    });
    expect(useBarStore.getState().selectedId).toBe('apps:calc');

    // User types next character "ch" -> Chrome ranks #1, Calculator drops to #2
    const seq2 = useBarStore.getState().beginQuery('ch');
    expect(useBarStore.getState().loading).toBe(false);
    useBarStore.getState().applyQueryResults({
      seq: seq2,
      items: [makeItem('apps:chrome', 'Chrome'), makeItem('apps:calc', '计算器')],
      done: true,
    });
    expect(useBarStore.getState().selectedId).toBe('apps:chrome');
    expect(useBarStore.getState().selectedIndex).toBe(0);
  });

  it('clears results immediately on empty input without invoking backend IPC', () => {
    const invokeSpy = vi.fn().mockResolvedValue(null);
    (window as unknown as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      invoke: invokeSpy,
    };

    dispatchSearchQuery('vscode');
    expect(invokeSpy).toHaveBeenCalledTimes(1);

    dispatchSearchQuery('   ');
    // Must not fire a second IPC call for empty input
    expect(invokeSpy).toHaveBeenCalledTimes(1);
    expect(useBarStore.getState().results).toEqual([]);
    expect(useBarStore.getState().loading).toBe(false);

    delete (window as unknown as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });
});

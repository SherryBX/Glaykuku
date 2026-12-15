import { create } from 'zustand';
import type { BackdropKind } from '@glaykuku/ipc-types';
import type { Locale } from '../i18n';
import type { DetachedViewSpec, QueryResultsPayload, SearchResultItem } from '../ipc/client';

export type ResultDisplayMode = 'inline' | 'panel';

export interface BarState {
  query: string;
  seq: number;
  lastResultSeq: number;
  results: SearchResultItem[];
  selectedId: string | null;
  selectedIndex: number;
  loading: boolean;
  isComposing: boolean;
  hint: string | null;
  errorMessage: string | null;
  displayMode: ResultDisplayMode;
  flyoutOpen: boolean;
  flyoutActionIndex: number;
  confirmDangerousKey: string | null;
  detachedView: DetachedViewSpec | null;
  visible: boolean;
  locale: Locale;
  backdropKind: BackdropKind;
  backdropUrl: string | null;
  setQuery: (query: string) => void;
  setLoading: (loading: boolean) => void;
  setComposing: (composing: boolean) => void;
  beginQuery: (text: string) => number;
  applyQueryResults: (payload: QueryResultsPayload) => boolean;
  setResults: (results: SearchResultItem[]) => void;
  setSelectedIndex: (index: number) => void;
  stepSelection: (delta: number) => void;
  setDisplayMode: (mode: ResultDisplayMode) => void;
  setFlyoutOpen: (open: boolean) => void;
  stepFlyoutAction: (delta: number) => void;
  setConfirmDangerousKey: (key: string | null) => void;
  setDetachedView: (spec: DetachedViewSpec | null) => void;
  setErrorMessage: (message: string | null) => void;
  setVisible: (visible: boolean) => void;
  setLocale: (locale: Locale) => void;
  setBackdrop: (kind: BackdropKind, url: string | null) => void;
  reset: () => void;
}

function resolveSelectionById(
  items: SearchResultItem[],
  currentSelectedId: string | null,
): { selectedId: string | null; selectedIndex: number } {
  if (items.length === 0) {
    return { selectedId: null, selectedIndex: 0 };
  }
  if (currentSelectedId !== null) {
    const preservedIdx = items.findIndex((item) => item.id === currentSelectedId);
    if (preservedIdx >= 0) {
      return { selectedId: currentSelectedId, selectedIndex: preservedIdx };
    }
  }
  const first = items[0];
  return { selectedId: first ? first.id : null, selectedIndex: 0 };
}

const initialState = {
  query: '',
  seq: 0,
  lastResultSeq: 0,
  results: [] as SearchResultItem[],
  selectedId: null as string | null,
  selectedIndex: 0,
  loading: false,
  isComposing: false,
  hint: null as string | null,
  errorMessage: null as string | null,
  /** ADR-0003: Inline mode is strictly the default; Panel mode is opt-in via settings. */
  displayMode: 'inline' as ResultDisplayMode,
  flyoutOpen: false,
  flyoutActionIndex: 0,
  confirmDangerousKey: null as string | null,
  detachedView: null as DetachedViewSpec | null,
  visible: false,
  locale: 'zh-CN' as Locale,
  backdropKind: 'snapshot' as BackdropKind,
  backdropUrl: null as string | null,
};

export const useBarStore = create<BarState>((set, get) => ({
  ...initialState,
  setQuery: (query) => {
    set({ query });
  },
  setLoading: (loading) => {
    set({ loading });
  },
  setComposing: (isComposing) => {
    set({ isComposing });
  },
  beginQuery: (text) => {
    const nextSeq = get().seq + 1;
    const isEmpty = text.trim().length === 0;
    if (isEmpty) {
      set({
        query: text,
        seq: nextSeq,
        lastResultSeq: nextSeq,
        results: [],
        selectedId: null,
        selectedIndex: 0,
        loading: false,
        hint: null,
        errorMessage: null,
        flyoutOpen: false,
        flyoutActionIndex: 0,
        confirmDangerousKey: null,
        detachedView: null,
      });
      return nextSeq;
    }
    // Keep existing results steady and avoid instant spinner flash; delayed timer activates
    // loading only when a slow provider exceeds 150ms.
    set({
      query: text,
      seq: nextSeq,
      errorMessage: null,
      flyoutOpen: false,
      flyoutActionIndex: 0,
      confirmDangerousKey: null,
    });
    return nextSeq;
  },
  applyQueryResults: (payload) => {
    const state = get();
    // Strictly drop stale or out-of-order batches from older queries.
    if (payload.seq < state.seq) {
      return false;
    }
    // Preserve user selection ONLY across incremental frames of the SAME query seq;
    // on a brand-new keystroke seq, always snap selection cleanly to the #1 best match.
    const sameSeq = payload.seq === state.lastResultSeq;
    const { selectedId, selectedIndex } = resolveSelectionById(
      payload.items,
      sameSeq ? state.selectedId : null,
    );
    set({
      seq: payload.seq,
      lastResultSeq: payload.seq,
      results: payload.items,
      selectedId,
      selectedIndex,
      loading: !payload.done,
      hint: payload.hint ?? null,
    });
    return true;
  },
  setResults: (results) => {
    set((state) => {
      const { selectedId, selectedIndex } = resolveSelectionById(results, state.selectedId);
      return { results, selectedId, selectedIndex };
    });
  },
  setSelectedIndex: (index) => {
    set((state) => {
      if (state.results.length === 0) {
        return { selectedIndex: 0, selectedId: null, confirmDangerousKey: null };
      }
      const clamped = Math.max(0, Math.min(index, state.results.length - 1));
      const item = state.results[clamped];
      return {
        selectedIndex: clamped,
        selectedId: item ? item.id : null,
        confirmDangerousKey: null,
        flyoutActionIndex: 0,
      };
    });
  },
  stepSelection: (delta) => {
    set((state) => {
      const count = state.results.length;
      if (count === 0) {
        return { selectedIndex: 0, selectedId: null };
      }
      const next = (((state.selectedIndex + delta) % count) + count) % count;
      const item = state.results[next];
      return {
        selectedIndex: next,
        selectedId: item ? item.id : null,
        confirmDangerousKey: null,
        flyoutActionIndex: 0,
      };
    });
  },
  setDisplayMode: (displayMode) => {
    set({ displayMode });
  },
  setFlyoutOpen: (flyoutOpen) => {
    set({ flyoutOpen, flyoutActionIndex: 0, confirmDangerousKey: null });
  },
  stepFlyoutAction: (delta) => {
    set((state) => {
      const selected = state.results[state.selectedIndex];
      const count = selected?.actions.length ?? 0;
      if (count === 0) {
        return { flyoutActionIndex: 0 };
      }
      const next = (((state.flyoutActionIndex + delta) % count) + count) % count;
      return { flyoutActionIndex: next, confirmDangerousKey: null };
    });
  },
  setConfirmDangerousKey: (confirmDangerousKey) => {
    set({ confirmDangerousKey });
  },
  setDetachedView: (detachedView) => {
    set({ detachedView, flyoutOpen: false, confirmDangerousKey: null });
  },
  setErrorMessage: (errorMessage) => {
    set({ errorMessage });
  },
  setVisible: (visible) => {
    set({ visible });
  },
  setLocale: (locale) => {
    set({ locale });
  },
  setBackdrop: (backdropKind, backdropUrl) => {
    set({ backdropKind, backdropUrl });
  },
  reset: () => {
    set((state) => ({
      query: '',
      seq: state.seq + 1,
      lastResultSeq: state.seq + 1,
      results: [],
      selectedId: null,
      selectedIndex: 0,
      loading: false,
      isComposing: false,
      hint: null,
      errorMessage: null,
      flyoutOpen: false,
      flyoutActionIndex: 0,
      confirmDangerousKey: null,
      detachedView: null,
    }));
  },
}));

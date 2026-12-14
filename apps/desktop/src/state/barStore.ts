import { create } from 'zustand';
import type { BackdropKind } from '@glaykuku/ipc-types';
import type { Locale } from '../i18n';

export interface BarResultSummary {
  id: string;
  title: string;
  subtitle?: string;
}

export interface BarState {
  query: string;
  results: BarResultSummary[];
  selectedIndex: number;
  visible: boolean;
  locale: Locale;
  backdropKind: BackdropKind;
  backdropUrl: string | null;
  setQuery: (query: string) => void;
  setResults: (results: BarResultSummary[]) => void;
  setSelectedIndex: (index: number) => void;
  setVisible: (visible: boolean) => void;
  setLocale: (locale: Locale) => void;
  setBackdrop: (kind: BackdropKind, url: string | null) => void;
  reset: () => void;
}

const initialState = {
  query: '',
  results: [] as BarResultSummary[],
  selectedIndex: 0,
  visible: false,
  locale: 'zh-CN' as Locale,
  backdropKind: 'snapshot' as BackdropKind,
  backdropUrl: null as string | null,
};

export const useBarStore = create<BarState>((set) => ({
  ...initialState,
  setQuery: (query) => {
    set({ query });
  },
  setResults: (results) => {
    set((state) => ({
      results,
      selectedIndex: results.length === 0 ? 0 : Math.min(state.selectedIndex, results.length - 1),
    }));
  },
  setSelectedIndex: (selectedIndex) => {
    set({ selectedIndex });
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
    set({ query: '', results: [], selectedIndex: 0 });
  },
}));

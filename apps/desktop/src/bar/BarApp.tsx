import { useCallback, useEffect, useRef, useState } from 'react';
import { useSystemAppearance, type ThemePreference } from '../design/theme';
import { useT } from '../i18n';
import {
  events,
  executeAction,
  getSettings,
  isAppSettings,
  notifyBarReady,
  openSettings,
  refreshIndex,
  resetFrecency,
  resizeBar,
  updateSettings,
  type AppSettings,
  type SearchAction,
  type SearchResultItem,
} from '../ipc/client';
import { dispatchSearchQuery, useQueryPipeline } from '../ipc/query';
import { useBarStore } from '../state/barStore';
import { ActionFlyout } from './ActionFlyout';
import { Avatar } from './Avatar';
import { AvatarMenu } from './AvatarMenu';
import { BarShell } from './BarShell';
import { DetachedView } from './DetachedView';
import { computeGhostSuffix, GhostCompletion } from './GhostCompletion';
import { InlineChip } from './InlineChip';
import { PANEL_MAX_ROWS, ResultPanel } from './ResultPanel';
import { SearchIcon } from './SearchIcon';
import { SearchInput } from './SearchInput';
import { useBarLifecycle } from './useBarLifecycle';

export interface BarAppProps {
  avatarSrc?: string | null;
  avatarSrc2x?: string | null;
  displayName?: string;
}

const SINGLE_ROW_WINDOW_HEIGHT = 136;
const AVATAR_MENU_WINDOW_HEIGHT = 424;
const FLYOUT_WINDOW_HEIGHT = 360;
const PANEL_WINDOW_HEIGHT = SINGLE_ROW_WINDOW_HEIGHT + 56 + PANEL_MAX_ROWS * 52;
const DETACHED_WINDOW_HEIGHT = 560;
const PREF_DISPLAY_MODE_KEY = 'gk.displayMode';
const PREF_THEME_KEY = 'gk.theme';

function parseThemePreference(value: string | null | undefined): ThemePreference {
  if (value === 'dark' || value === 'light' || value === 'system') {
    return value;
  }
  return 'system';
}

type TriggerI18nKey =
  'bar.triggerWeb' | 'bar.triggerCalc' | 'bar.triggerCommands' | 'bar.triggerFiles';

function detectTriggerKey(query: string): TriggerI18nKey | null {
  if (query.startsWith('?') || query.startsWith('？')) {
    return 'bar.triggerWeb';
  }
  if (query.startsWith('=')) {
    return 'bar.triggerCalc';
  }
  if (query.startsWith('>')) {
    return 'bar.triggerCommands';
  }
  if (/^f\s/i.test(query)) {
    return 'bar.triggerFiles';
  }
  return null;
}

export function BarApp({ avatarSrc, avatarSrc2x, displayName }: BarAppProps = {}) {
  const t = useT();
  const inputRef = useRef<HTMLInputElement | null>(null);
  const errorTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastRequestedHeightRef = useRef<number>(SINGLE_ROW_WINDOW_HEIGHT);
  const [avatarMenuOpen, setAvatarMenuOpen] = useState(false);
  const [themePreference, setThemePreference] = useState<ThemePreference>('system');
  const [activeTheme, setActiveTheme] = useState<'dark' | 'light'>(() =>
    typeof document !== 'undefined' && document.documentElement.dataset['theme'] === 'light'
      ? 'light'
      : 'dark',
  );

  const query = useBarStore((state) => state.query);
  const seq = useBarStore((state) => state.seq);
  const lastResultSeq = useBarStore((state) => state.lastResultSeq);
  const results = useBarStore((state) => state.results);
  const selectedIndex = useBarStore((state) => state.selectedIndex);
  const loading = useBarStore((state) => state.loading);
  const isComposing = useBarStore((state) => state.isComposing);
  const hint = useBarStore((state) => state.hint);
  const errorMessage = useBarStore((state) => state.errorMessage);
  const displayMode = useBarStore((state) => state.displayMode);
  const flyoutOpen = useBarStore((state) => state.flyoutOpen);
  const flyoutActionIndex = useBarStore((state) => state.flyoutActionIndex);
  const confirmDangerousKey = useBarStore((state) => state.confirmDangerousKey);
  const detachedView = useBarStore((state) => state.detachedView);
  const backdropUrl = useBarStore((state) => state.backdropUrl);

  const setSelectedIndex = useBarStore((state) => state.setSelectedIndex);
  const setDisplayMode = useBarStore((state) => state.setDisplayMode);
  const setFlyoutOpen = useBarStore((state) => state.setFlyoutOpen);
  const setConfirmDangerousKey = useBarStore((state) => state.setConfirmDangerousKey);
  const setDetachedView = useBarStore((state) => state.setDetachedView);
  const setErrorMessage = useBarStore((state) => state.setErrorMessage);
  const setLocale = useBarStore((state) => state.setLocale);

  useSystemAppearance(themePreference);
  useQueryPipeline();
  const { motionClassName, requestHide } = useBarLifecycle(inputRef, {
    onHidden: () => {
      setAvatarMenuOpen(false);
    },
  });

  const selectedItem: SearchResultItem | undefined = results[selectedIndex];
  const ghostSuffix = computeGhostSuffix(query, selectedItem);

  const showTransientError = useCallback(
    (message: string) => {
      setErrorMessage(message);
      if (errorTimerRef.current !== null) {
        clearTimeout(errorTimerRef.current);
      }
      errorTimerRef.current = setTimeout(() => {
        useBarStore.getState().setErrorMessage(null);
        errorTimerRef.current = null;
      }, 2000);
    },
    [setErrorMessage],
  );

  useEffect(() => {
    return () => {
      if (errorTimerRef.current !== null) {
        clearTimeout(errorTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!avatarMenuOpen) {
      return undefined;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setAvatarMenuOpen(false);
        inputRef.current?.focus({ preventScroll: true });
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [avatarMenuOpen]);

  const applyPersistedSettings = useCallback(
    (settings: AppSettings) => {
      if (settings.displayMode === 'panel' || settings.displayMode === 'inline') {
        setDisplayMode(settings.displayMode);
      }
      const nextThemePref = parseThemePreference(settings.theme);
      setThemePreference(nextThemePref);
      if (nextThemePref === 'dark' || nextThemePref === 'light') {
        setActiveTheme(nextThemePref);
      } else if (typeof document !== 'undefined') {
        setActiveTheme(document.documentElement.dataset['theme'] === 'light' ? 'light' : 'dark');
      }
      setLocale(settings.locale.toLowerCase().startsWith('en') ? 'en' : 'zh-CN');
    },
    [setDisplayMode, setLocale],
  );

  useEffect(() => {
    try {
      const savedMode = window.localStorage.getItem(PREF_DISPLAY_MODE_KEY);
      if (savedMode === 'panel' || savedMode === 'inline') {
        setDisplayMode(savedMode);
      }
      const savedTheme = window.localStorage.getItem(PREF_THEME_KEY);
      if (savedTheme === 'light' || savedTheme === 'dark') {
        setThemePreference(savedTheme);
        setActiveTheme(savedTheme);
        document.documentElement.dataset['theme'] = savedTheme;
      }
    } catch {
      // Ignore storage errors in sandboxed/headless environments.
    }

    if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    let unlisten: (() => void) | null = null;

    const sync = async () => {
      try {
        const snapshot: unknown = await getSettings();
        if (!signal.aborted && isAppSettings(snapshot)) {
          applyPersistedSettings(snapshot);
        }
      } catch {
        // Ignore in mock/visual harnesses where get_settings is unmocked.
      }
      try {
        const stop = await events.appSettings.listen((event) => {
          if (!signal.aborted) {
            applyPersistedSettings(event.payload);
          }
        });
        if (signal.aborted) {
          stop();
        } else {
          unlisten = stop;
        }
      } catch {
        // Ignore outside full Tauri event runtime.
      }
    };

    void sync();

    return () => {
      controller.abort();
      unlisten?.();
    };
  }, [applyPersistedSettings, setDisplayMode]);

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

  // Synchronize native window height downward while keeping top edge fixed (M03-15/16/17).
  const showPanel =
    displayMode === 'panel' &&
    query.trim().length > 0 &&
    results.length > 0 &&
    !flyoutOpen &&
    !avatarMenuOpen &&
    detachedView === null;

  useEffect(() => {
    if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
      return;
    }
    let targetHeight = SINGLE_ROW_WINDOW_HEIGHT;
    if (detachedView !== null) {
      targetHeight = DETACHED_WINDOW_HEIGHT;
    } else if (avatarMenuOpen) {
      targetHeight = AVATAR_MENU_WINDOW_HEIGHT;
    } else if (flyoutOpen) {
      targetHeight = FLYOUT_WINDOW_HEIGHT;
    } else if (showPanel) {
      // Keep native HWND size fixed while Panel Mode is open so fluctuating result counts never
      // trigger costly Win32 SetWindowPos / WebView2 surface reallocations on every keystroke.
      targetHeight = PANEL_WINDOW_HEIGHT;
    }
    if (targetHeight === lastRequestedHeightRef.current) {
      return;
    }
    lastRequestedHeightRef.current = targetHeight;
    void resizeBar(targetHeight).catch(() => {
      // Ignore outside native Tauri shell.
    });
  }, [avatarMenuOpen, detachedView, flyoutOpen, showPanel]);

  const runItemAction = useCallback(
    (item: SearchResultItem | undefined, action: SearchAction | undefined) => {
      if (!item || !action) {
        return;
      }
      const confirmKey = `${item.id}::${action.id}`;
      if (action.dangerous === true && confirmDangerousKey !== confirmKey) {
        setFlyoutOpen(false);
        setConfirmDangerousKey(confirmKey);
        return;
      }
      setConfirmDangerousKey(null);
      setFlyoutOpen(false);

      const currentQuery = useBarStore.getState().query;
      if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
        if (item.view === 'detached') {
          setDetachedView({
            providerId: item.providerId,
            itemId: item.id,
            title: item.title,
          });
        }
        return;
      }

      void executeAction(item.id, action.id, currentQuery || null)
        .then((outcome) => {
          if (outcome.detachedView) {
            setDetachedView(outcome.detachedView);
          } else if (outcome.hide) {
            requestHide('executed');
          }
        })
        .catch(() => {
          showTransientError(action.title);
        });
    },
    [
      confirmDangerousKey,
      requestHide,
      setConfirmDangerousKey,
      setDetachedView,
      setFlyoutOpen,
      showTransientError,
    ],
  );

  const handleQueryChange = useCallback((nextText: string) => {
    setAvatarMenuOpen(false);
    dispatchSearchQuery(nextText);
  }, []);

  const handleToggleAvatarMenu = useCallback(() => {
    setFlyoutOpen(false);
    const currentTheme =
      typeof document !== 'undefined' && document.documentElement.dataset['theme'] === 'light'
        ? 'light'
        : 'dark';
    setActiveTheme(currentTheme);
    setAvatarMenuOpen((prev) => !prev);
  }, [setFlyoutOpen]);

  const handleToggleDisplayMode = useCallback(() => {
    const next = displayMode === 'panel' ? 'inline' : 'panel';
    setDisplayMode(next);
    try {
      window.localStorage.setItem(PREF_DISPLAY_MODE_KEY, next);
    } catch {
      // Ignore storage errors.
    }
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      void updateSettings({ displayMode: next }).catch(() => {
        // Ignore outside native Tauri shell.
      });
    }
    setAvatarMenuOpen(false);
    inputRef.current?.focus({ preventScroll: true });
  }, [displayMode, setDisplayMode]);

  const handleExpandPanelMode = useCallback(() => {
    setDisplayMode('panel');
    try {
      window.localStorage.setItem(PREF_DISPLAY_MODE_KEY, 'panel');
    } catch {
      // Ignore storage errors.
    }
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      void updateSettings({ displayMode: 'panel' }).catch(() => {
        // Ignore outside native Tauri shell.
      });
    }
    inputRef.current?.focus({ preventScroll: true });
  }, [setDisplayMode]);

  const handleToggleTheme = useCallback(() => {
    const next = activeTheme === 'light' ? 'dark' : 'light';
    setThemePreference(next);
    setActiveTheme(next);
    if (typeof document !== 'undefined') {
      document.documentElement.dataset['theme'] = next;
    }
    try {
      window.localStorage.setItem(PREF_THEME_KEY, next);
    } catch {
      // Ignore storage errors.
    }
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      void updateSettings({ theme: next }).catch(() => {
        // Ignore outside native Tauri shell.
      });
    }
    setAvatarMenuOpen(false);
    inputRef.current?.focus({ preventScroll: true });
  }, [activeTheme]);

  const handleOpenSettings = useCallback(() => {
    setAvatarMenuOpen(false);
    setFlyoutOpen(false);
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      void openSettings(null).catch(() => {
        // Ignore outside native Tauri shell.
      });
    }
  }, [setFlyoutOpen]);

  const handleRefreshIndex = useCallback(() => {
    setAvatarMenuOpen(false);
    void refreshIndex()
      .then(() => {
        const current = useBarStore.getState().query;
        if (current.trim().length > 0) {
          dispatchSearchQuery(current);
        }
      })
      .catch(() => {
        // Ignore outside native Tauri shell.
      });
    inputRef.current?.focus({ preventScroll: true });
  }, []);

  const handleResetFrecency = useCallback(() => {
    setAvatarMenuOpen(false);
    void resetFrecency().catch(() => {
      // Ignore outside native Tauri shell.
    });
    inputRef.current?.focus({ preventScroll: true });
  }, []);

  const handleAcceptGhostCompletion = useCallback(() => {
    if (!selectedItem?.completion) {
      return;
    }
    dispatchSearchQuery(selectedItem.completion);
    const el = inputRef.current;
    if (el) {
      const end = selectedItem.completion.length;
      window.requestAnimationFrame(() => {
        el.setSelectionRange(end, end);
      });
    }
  }, [selectedItem]);

  const handleExecutePrimary = useCallback(() => {
    runItemAction(selectedItem, selectedItem?.actions[0]);
  }, [runItemAction, selectedItem]);

  const handleExecuteSecondary = useCallback(() => {
    runItemAction(selectedItem, selectedItem?.actions[1] ?? selectedItem?.actions[0]);
  }, [runItemAction, selectedItem]);

  const handleExecuteAlternate = useCallback(() => {
    const reveal = selectedItem?.actions.find((a) => a.id === 'reveal');
    runItemAction(selectedItem, reveal ?? selectedItem?.actions[1] ?? selectedItem?.actions[0]);
  }, [runItemAction, selectedItem]);

  const handleExecuteFlyoutAction = useCallback(() => {
    const action = selectedItem?.actions[flyoutActionIndex];
    runItemAction(selectedItem, action);
  }, [flyoutActionIndex, runItemAction, selectedItem]);

  const handleQuickExecuteIndex = useCallback(
    (index: number) => {
      const target = results[index];
      runItemAction(target, target?.actions[0]);
    },
    [results, runItemAction],
  );

  const handleCopyCandidate = useCallback(() => {
    if (!selectedItem) {
      return;
    }
    if (typeof navigator !== 'undefined' && 'clipboard' in navigator) {
      void navigator.clipboard.writeText(selectedItem.title).catch(() => {
        // Clipboard permission unavailable in headless tests.
      });
    }
  }, [selectedItem]);

  const showInlineChip =
    detachedView === null &&
    (displayMode === 'inline' ||
      confirmDangerousKey !== null ||
      errorMessage !== null ||
      results.length === 0);

  const chipNode = showInlineChip ? (
    <InlineChip
      query={query}
      results={results}
      selectedIndex={selectedIndex}
      loading={loading}
      isComposing={isComposing}
      pendingQuery={lastResultSeq < seq}
      hint={hint}
      errorMessage={errorMessage}
      confirmDangerous={confirmDangerousKey !== null}
      onExecutePrimary={handleExecutePrimary}
      onExpandPanel={handleExpandPanelMode}
    />
  ) : null;

  let flyoutNode = null;
  if (detachedView !== null) {
    flyoutNode = <DetachedView spec={detachedView} />;
  } else if (avatarMenuOpen) {
    flyoutNode = (
      <AvatarMenu
        displayMode={displayMode}
        theme={activeTheme}
        onOpenSettings={handleOpenSettings}
        onToggleDisplayMode={handleToggleDisplayMode}
        onToggleTheme={handleToggleTheme}
        onRefreshIndex={handleRefreshIndex}
        onResetFrecency={handleResetFrecency}
        onHideBar={() => {
          setAvatarMenuOpen(false);
          requestHide('esc');
        }}
      />
    );
  } else if (flyoutOpen && selectedItem && selectedItem.actions.length > 0) {
    flyoutNode = (
      <ActionFlyout
        actions={selectedItem.actions}
        selectedIndex={flyoutActionIndex}
        onSelectIndex={(idx) => {
          useBarStore.setState({ flyoutActionIndex: idx });
        }}
        onExecute={(action) => {
          runItemAction(selectedItem, action);
        }}
      />
    );
  } else if (showPanel) {
    flyoutNode = (
      <ResultPanel
        results={results}
        selectedIndex={selectedIndex}
        onSelectIndex={setSelectedIndex}
        onExecuteIndex={(idx) => {
          const target = results[idx];
          runItemAction(target, target?.actions[0]);
        }}
      />
    );
  }

  const triggerKey = detectTriggerKey(query);
  const triggerLabel = triggerKey ? t(triggerKey) : null;

  return (
    <BarShell
      leftSlot={<SearchIcon loading={loading} active={query.trim().length > 0} />}
      triggerLabel={triggerLabel}
      backdropImageUrl={backdropUrl}
      {...(motionClassName !== undefined ? { motionClassName } : {})}
      onHideBar={requestHide}
      chip={chipNode}
      flyout={flyoutNode}
      rightSlot={
        <Avatar
          src={avatarSrc ?? null}
          src2x={avatarSrc2x ?? null}
          onOpenMenu={handleToggleAvatarMenu}
          {...(displayName !== undefined ? { displayName } : {})}
        />
      }
    >
      <GhostCompletion query={query} item={selectedItem} />
      <SearchInput
        inputRef={inputRef}
        hasGhostCompletion={ghostSuffix !== null}
        onQueryChange={handleQueryChange}
        onHideBar={requestHide}
        onAcceptGhostCompletion={handleAcceptGhostCompletion}
        onExecutePrimary={handleExecutePrimary}
        onExecuteSecondary={handleExecuteSecondary}
        onExecuteAlternate={handleExecuteAlternate}
        onExecuteFlyoutAction={handleExecuteFlyoutAction}
        onQuickExecuteIndex={handleQuickExecuteIndex}
        onCopyCandidate={handleCopyCandidate}
        onOpenSettings={handleOpenSettings}
      />
    </BarShell>
  );
}

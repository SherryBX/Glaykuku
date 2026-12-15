import { useCallback, useEffect, useState, type SubmitEvent } from 'react';
import { KeycapGroup } from '../bar/KeycapGroup';
import { useSystemAppearance, type ThemePreference } from '../design/theme';
import { useT } from '../i18n';
import {
  events,
  getSettings,
  isAppError,
  isAppSettings,
  refreshIndex,
  resetFrecency,
  updateSettings,
  type AppSettings,
  type UpdateSettingsPatch,
} from '../ipc/client';
import { useBarStore } from '../state/barStore';
import styles from './SettingsApp.module.css';

type SettingsSection = 'general' | 'appearance' | 'search' | 'about';

const HOTKEY_PRESETS = ['Alt+Space', 'Alt+Q', 'Super+Alt+Space'] as const;

const DEFAULT_SETTINGS: AppSettings = {
  hotkey: 'Alt+Space',
  positionMode: 'center',
  hasRememberedPosition: false,
  displayMode: 'inline',
  theme: 'system',
  locale: 'zh-CN',
  autostart: true,
  respondInFullscreen: false,
  appVersion: '0.1.0',
};

function parseSection(value: string | null | undefined): SettingsSection {
  if (value === 'appearance' || value === 'search' || value === 'about') {
    return value;
  }
  return 'general';
}

function parseThemePref(value: string): ThemePreference {
  if (value === 'dark' || value === 'light' || value === 'system') {
    return value;
  }
  return 'system';
}

function getInitialSectionFromLocation(): SettingsSection {
  if (typeof window === 'undefined') {
    return 'general';
  }
  const params = new URLSearchParams(window.location.search);
  return parseSection(params.get('section'));
}

function formatRecordedHotkey(event: KeyboardEvent): string | null {
  const modifiers: string[] = [];
  if (event.ctrlKey) {
    modifiers.push('Ctrl');
  }
  if (event.altKey) {
    modifiers.push('Alt');
  }
  if (event.shiftKey) {
    modifiers.push('Shift');
  }
  if (event.metaKey) {
    modifiers.push('Super');
  }
  if (modifiers.length === 0) {
    return null;
  }
  const rawKey = event.key;
  if (
    rawKey === 'Control' ||
    rawKey === 'Alt' ||
    rawKey === 'Shift' ||
    rawKey === 'Meta' ||
    rawKey === 'Process'
  ) {
    return null;
  }
  const normalizedKey =
    rawKey === ' ' || event.code === 'Space'
      ? 'Space'
      : rawKey.length === 1
        ? rawKey.toUpperCase()
        : rawKey;
  return [...modifiers, normalizedKey].join('+');
}

export function SettingsApp() {
  const t = useT();
  const setLocale = useBarStore((state) => state.setLocale);
  const [section, setSection] = useState<SettingsSection>(getInitialSectionFromLocation);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [customHotkey, setCustomHotkey] = useState<string>(DEFAULT_SETTINGS.hotkey);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [statusMessage, setStatusMessage] = useState<{ kind: 'ok' | 'error'; text: string } | null>(
    null,
  );
  const [refreshingIndex, setRefreshingIndex] = useState(false);

  const themePreference = parseThemePref(settings.theme);
  useSystemAppearance(themePreference);

  const applySnapshot = useCallback(
    (snapshot: AppSettings) => {
      setSettings(snapshot);
      setCustomHotkey(snapshot.hotkey);
      setLocale(snapshot.locale.toLowerCase().startsWith('en') ? 'en' : 'zh-CN');
      if (snapshot.theme === 'dark' || snapshot.theme === 'light') {
        document.documentElement.dataset['theme'] = snapshot.theme;
      }
    },
    [setLocale],
  );

  useEffect(() => {
    if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    const unlisteners: Array<() => void> = [];

    const hydrate = async () => {
      try {
        const snapshot: unknown = await getSettings();
        if (!signal.aborted && isAppSettings(snapshot)) {
          applySnapshot(snapshot);
        }
      } catch {
        // Ignore in non-Tauri preview/test runs.
      }
      try {
        const [unlistenSettings, unlistenNav] = await Promise.all([
          events.appSettings.listen((event) => {
            if (!signal.aborted) {
              applySnapshot(event.payload);
            }
          }),
          events.settingsNavigated.listen((event) => {
            if (!signal.aborted) {
              setSection(parseSection(event.payload.section));
            }
          }),
        ]);
        if (signal.aborted) {
          unlistenSettings();
          unlistenNav();
          return;
        }
        unlisteners.push(unlistenSettings, unlistenNav);
      } catch {
        // Ignore outside full Tauri event runtime.
      }
    };

    void hydrate();

    return () => {
      controller.abort();
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [applySnapshot]);

  const showStatus = useCallback((kind: 'ok' | 'error', text: string) => {
    setStatusMessage({ kind, text });
  }, []);

  const commitPatch = useCallback(
    async (patch: UpdateSettingsPatch, savedText?: string) => {
      setStatusMessage(null);
      if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
        const next: AppSettings = {
          ...settings,
          hotkey: patch.hotkey ?? settings.hotkey,
          positionMode: patch.positionMode ?? settings.positionMode,
          hasRememberedPosition:
            patch.positionMode != null || patch.resetPosition === true
              ? false
              : settings.hasRememberedPosition,
          displayMode: patch.displayMode ?? settings.displayMode,
          theme: patch.theme ?? settings.theme,
          locale: patch.locale ?? settings.locale,
          autostart: patch.autostart ?? settings.autostart,
          respondInFullscreen: patch.respondInFullscreen ?? settings.respondInFullscreen,
        };
        applySnapshot(next);
        showStatus('ok', savedText ?? t('settings.saved'));
        return;
      }

      try {
        const updated = await updateSettings(patch);
        applySnapshot(updated);
        showStatus('ok', savedText ?? t('settings.saved'));
      } catch (err: unknown) {
        const reason = isAppError(err)
          ? err.message
          : err instanceof Error
            ? err.message
            : String(err);
        showStatus('error', `${t('settings.errorPrefix')}${reason}`);
      }
    },
    [applySnapshot, settings, showStatus, t],
  );

  const handleCustomHotkeySubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = customHotkey.trim();
    if (!trimmed) {
      return;
    }
    void commitPatch({ hotkey: trimmed });
  };

  useEffect(() => {
    if (!recordingHotkey) {
      return undefined;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setRecordingHotkey(false);
        return;
      }
      const combo = formatRecordedHotkey(event);
      if (combo) {
        setRecordingHotkey(false);
        setCustomHotkey(combo);
        void commitPatch({ hotkey: combo });
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [commitPatch, recordingHotkey]);

  const handleRefreshIndex = async () => {
    setRefreshingIndex(true);
    setStatusMessage(null);
    try {
      if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
        await refreshIndex();
      }
      showStatus('ok', t('settings.index.done'));
    } catch (err: unknown) {
      const reason = isAppError(err) ? err.message : String(err);
      showStatus('error', `${t('settings.errorPrefix')}${reason}`);
    } finally {
      setRefreshingIndex(false);
    }
  };

  const handleResetFrecency = async () => {
    setStatusMessage(null);
    try {
      if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
        await resetFrecency();
      }
      showStatus('ok', t('settings.frecency.done'));
    } catch (err: unknown) {
      const reason = isAppError(err) ? err.message : String(err);
      showStatus('error', `${t('settings.errorPrefix')}${reason}`);
    }
  };

  const navItems: Array<{ id: SettingsSection; label: string }> = [
    { id: 'general', label: t('settings.nav.general') },
    { id: 'appearance', label: t('settings.nav.appearance') },
    { id: 'search', label: t('settings.nav.search') },
    { id: 'about', label: t('settings.nav.about') },
  ];

  return (
    <div className={styles.shell} data-testid="gk-settings-shell">
      <aside className={styles.sidebar} aria-label={t('settings.title')}>
        <div className={styles.brand}>
          <span className={styles.brandMark} aria-hidden="true">
            <svg
              className={styles.brandSvg}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <circle cx="12" cy="12" r="7.5" opacity="0.42" />
              <path
                d="M12 6.2 15.8 12 12 17.8 8.2 12Z"
                fill="currentColor"
                stroke="none"
                opacity="0.92"
              />
            </svg>
          </span>
          <div className={styles.brandMeta}>
            <span className={styles.brandName}>Glaykuku</span>
            <span className={styles.brandSub}>{t('settings.subtitle')}</span>
          </div>
        </div>

        <nav aria-label={t('settings.title')}>
          <ul className={styles.navList}>
            {navItems.map((item) => {
              const active = section === item.id;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className={`${styles.navButton ?? ''} ${active ? (styles.navButtonActive ?? '') : ''}`.trim()}
                    data-testid={`gk-settings-nav-${item.id}`}
                    aria-current={active ? 'page' : undefined}
                    onClick={() => {
                      setSection(item.id);
                      setStatusMessage(null);
                    }}
                  >
                    <svg
                      className={styles.navIcon}
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.75"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      {item.id === 'general' ? (
                        <>
                          <line x1="4" x2="20" y1="6" y2="6" />
                          <line x1="4" x2="20" y1="12" y2="12" />
                          <line x1="4" x2="20" y1="18" y2="18" />
                          <circle cx="9" cy="6" r="2" />
                          <circle cx="15" cy="12" r="2" />
                          <circle cx="11" cy="18" r="2" />
                        </>
                      ) : null}
                      {item.id === 'appearance' ? (
                        <>
                          <circle cx="12" cy="12" r="4" />
                          <path d="M12 2v2" />
                          <path d="M12 20v2" />
                          <path d="m4.93 4.93 1.41 1.41" />
                          <path d="m17.66 17.66 1.41 1.41" />
                          <path d="M2 12h2" />
                          <path d="M20 12h2" />
                        </>
                      ) : null}
                      {item.id === 'search' ? (
                        <>
                          <circle cx="11" cy="11" r="7" />
                          <path d="m20 20-3.5-3.5" />
                        </>
                      ) : null}
                      {item.id === 'about' ? (
                        <>
                          <circle cx="12" cy="12" r="9" />
                          <path d="M12 16v-4" />
                          <path d="M12 8h.01" />
                        </>
                      ) : null}
                    </svg>
                    <span>{item.label}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>

        <div className={styles.sidebarFooter}>v{settings.appVersion}</div>
      </aside>

      <main className={`${styles.content ?? ''} gk-scrollable`.trim()}>
        {section === 'general' ? (
          <section className={styles.section} data-testid="gk-settings-section-general">
            <header className={styles.sectionHeader}>
              <h1 className={styles.heading}>{t('settings.general.heading')}</h1>
              <p className={styles.lead}>{t('settings.general.desc')}</p>
            </header>

            <div className={styles.card}>
              <div className={styles.rowColumn}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.hotkey.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.hotkey.desc')}</span>
                </div>
                <div className={styles.hotkeyControls}>
                  <div
                    className={styles.segmented}
                    role="radiogroup"
                    aria-label={t('settings.hotkey.label')}
                  >
                    {HOTKEY_PRESETS.map((preset) => {
                      const active = settings.hotkey.toLowerCase() === preset.toLowerCase();
                      return (
                        <button
                          key={preset}
                          type="button"
                          role="radio"
                          aria-checked={active}
                          className={`${styles.segOption ?? ''} ${active ? (styles.segOptionActive ?? '') : ''}`.trim()}
                          onClick={() => {
                            void commitPatch({ hotkey: preset });
                          }}
                        >
                          {preset}
                        </button>
                      );
                    })}
                  </div>
                  <button
                    type="button"
                    className={`${styles.actionButton ?? ''} ${
                      recordingHotkey ? (styles.recordButtonActive ?? '') : ''
                    }`.trim()}
                    data-testid="gk-settings-hotkey-record"
                    onClick={() => {
                      setRecordingHotkey((prev) => !prev);
                      setStatusMessage(null);
                    }}
                  >
                    {recordingHotkey
                      ? `${t('settings.hotkey.recording')} (${t('settings.hotkey.recordCancel')})`
                      : t('settings.hotkey.record')}
                  </button>
                </div>
                <form className={styles.customHotkeyForm} onSubmit={handleCustomHotkeySubmit}>
                  <input
                    type="text"
                    className={styles.textInput}
                    value={customHotkey}
                    onChange={(event) => {
                      setCustomHotkey(event.target.value);
                    }}
                    placeholder={t('settings.hotkey.customPlaceholder')}
                    aria-label={t('settings.hotkey.label')}
                    data-testid="gk-settings-hotkey-input"
                  />
                  <button
                    type="submit"
                    className={styles.actionButton}
                    data-testid="gk-settings-hotkey-apply"
                  >
                    {t('settings.hotkey.apply')}
                  </button>
                </form>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.autostart.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.autostart.desc')}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.autostart}
                  aria-label={t('settings.autostart.label')}
                  data-testid="gk-settings-autostart-toggle"
                  className={`${styles.toggle ?? ''} ${settings.autostart ? (styles.toggleChecked ?? '') : ''}`.trim()}
                  onClick={() => {
                    void commitPatch({ autostart: !settings.autostart });
                  }}
                >
                  <span className={styles.toggleThumb} />
                </button>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.fullscreen.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.fullscreen.desc')}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.respondInFullscreen}
                  aria-label={t('settings.fullscreen.label')}
                  className={`${styles.toggle ?? ''} ${settings.respondInFullscreen ? (styles.toggleChecked ?? '') : ''}`.trim()}
                  onClick={() => {
                    void commitPatch({ respondInFullscreen: !settings.respondInFullscreen });
                  }}
                >
                  <span className={styles.toggleThumb} />
                </button>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.locale.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.locale.desc')}</span>
                </div>
                <div
                  className={styles.segmented}
                  role="radiogroup"
                  aria-label={t('settings.locale.label')}
                >
                  <button
                    type="button"
                    role="radio"
                    aria-checked={!settings.locale.toLowerCase().startsWith('en')}
                    className={`${styles.segOption ?? ''} ${!settings.locale.toLowerCase().startsWith('en') ? (styles.segOptionActive ?? '') : ''}`.trim()}
                    onClick={() => {
                      void commitPatch({ locale: 'zh-CN' });
                    }}
                  >
                    {t('settings.locale.zh')}
                  </button>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={settings.locale.toLowerCase().startsWith('en')}
                    className={`${styles.segOption ?? ''} ${settings.locale.toLowerCase().startsWith('en') ? (styles.segOptionActive ?? '') : ''}`.trim()}
                    onClick={() => {
                      void commitPatch({ locale: 'en' });
                    }}
                  >
                    {t('settings.locale.en')}
                  </button>
                </div>
              </div>
            </div>
          </section>
        ) : null}

        {section === 'appearance' ? (
          <section className={styles.section} data-testid="gk-settings-section-appearance">
            <header className={styles.sectionHeader}>
              <h1 className={styles.heading}>{t('settings.appearance.heading')}</h1>
              <p className={styles.lead}>{t('settings.appearance.desc')}</p>
            </header>

            {(() => {
              const effectiveDark =
                settings.theme === 'dark' ||
                (settings.theme === 'system' &&
                  (typeof document === 'undefined' ||
                    document.documentElement.dataset['theme'] !== 'light'));
              return (
                <div
                  className={`${styles.previewStage ?? ''} ${
                    effectiveDark
                      ? (styles.previewStageDark ?? '')
                      : (styles.previewStageLight ?? '')
                  }`.trim()}
                  data-testid="gk-settings-preview"
                  aria-label={t('settings.appearance.previewLabel')}
                >
                  <div className={styles.previewBar}>
                    <svg
                      className={styles.previewIcon}
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="1.75"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      aria-hidden="true"
                    >
                      <circle cx="11" cy="11" r="7" />
                      <path d="m20 20-3.5-3.5" />
                    </svg>
                    <span className={styles.previewQuery}>
                      {settings.displayMode === 'inline'
                        ? 'code'
                        : t('settings.appearance.previewSampleApp')}
                    </span>
                    {settings.displayMode === 'inline' ? (
                      <span className={styles.previewChip}>
                        <span>{t('settings.appearance.previewSampleApp')}</span>
                        <span aria-hidden="true">↵</span>
                      </span>
                    ) : null}
                    <span className={styles.previewAvatar} aria-hidden="true" />
                  </div>
                  {settings.displayMode === 'panel' ? (
                    <div className={styles.previewPanel} aria-hidden="true">
                      <div
                        className={`${styles.previewRow ?? ''} ${styles.previewRowActive ?? ''}`.trim()}
                      >
                        <span>{t('settings.appearance.previewSampleApp')}</span>
                        <span className={styles.previewRowSub}>
                          {t('settings.appearance.previewSampleSub')} · ↵
                        </span>
                      </div>
                      <div className={styles.previewRow}>
                        <span>{t('settings.appearance.previewSampleAlt')}</span>
                        <span className={styles.previewRowSub}>
                          {t('settings.appearance.previewSampleSub')}
                        </span>
                      </div>
                    </div>
                  ) : null}
                </div>
              );
            })()}

            <div className={styles.card}>
              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.theme.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.theme.desc')}</span>
                </div>
                <div
                  className={styles.segmented}
                  role="radiogroup"
                  aria-label={t('settings.theme.label')}
                >
                  {(
                    [
                      { id: 'system', label: t('settings.theme.system') },
                      { id: 'dark', label: t('settings.theme.dark') },
                      { id: 'light', label: t('settings.theme.light') },
                    ] as const
                  ).map((opt) => {
                    const active = settings.theme === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        role="radio"
                        aria-checked={active}
                        data-testid={`gk-settings-theme-${opt.id}`}
                        className={`${styles.segOption ?? ''} ${active ? (styles.segOptionActive ?? '') : ''}`.trim()}
                        onClick={() => {
                          void commitPatch({ theme: opt.id });
                        }}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.displayMode.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.displayMode.desc')}</span>
                </div>
                <div
                  className={styles.segmented}
                  role="radiogroup"
                  aria-label={t('settings.displayMode.label')}
                >
                  <button
                    type="button"
                    role="radio"
                    aria-checked={settings.displayMode === 'inline'}
                    data-testid="gk-settings-mode-inline"
                    className={`${styles.segOption ?? ''} ${settings.displayMode === 'inline' ? (styles.segOptionActive ?? '') : ''}`.trim()}
                    onClick={() => {
                      void commitPatch({ displayMode: 'inline' });
                    }}
                  >
                    {t('bar.modeInline')}
                  </button>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={settings.displayMode === 'panel'}
                    data-testid="gk-settings-mode-panel"
                    className={`${styles.segOption ?? ''} ${settings.displayMode === 'panel' ? (styles.segOptionActive ?? '') : ''}`.trim()}
                    onClick={() => {
                      void commitPatch({ displayMode: 'panel' });
                    }}
                  >
                    {t('bar.modePanel')}
                  </button>
                </div>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.position.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.position.desc')}</span>
                </div>
                <div className={styles.hotkeyControls}>
                  <div
                    className={styles.segmented}
                    role="radiogroup"
                    aria-label={t('settings.position.label')}
                  >
                    <button
                      type="button"
                      role="radio"
                      aria-checked={settings.positionMode !== 'top28'}
                      className={`${styles.segOption ?? ''} ${settings.positionMode !== 'top28' ? (styles.segOptionActive ?? '') : ''}`.trim()}
                      onClick={() => {
                        void commitPatch({ positionMode: 'center' });
                      }}
                    >
                      {t('settings.position.center')}
                    </button>
                    <button
                      type="button"
                      role="radio"
                      aria-checked={settings.positionMode === 'top28'}
                      className={`${styles.segOption ?? ''} ${settings.positionMode === 'top28' ? (styles.segOptionActive ?? '') : ''}`.trim()}
                      onClick={() => {
                        void commitPatch({ positionMode: 'top28' });
                      }}
                    >
                      {t('settings.position.top28')}
                    </button>
                  </div>
                  {settings.hasRememberedPosition ? (
                    <button
                      type="button"
                      className={styles.actionButton}
                      data-testid="gk-settings-reset-position"
                      onClick={() => {
                        void commitPatch({ resetPosition: true });
                      }}
                    >
                      {t('settings.position.reset')}
                    </button>
                  ) : null}
                </div>
              </div>
            </div>
          </section>
        ) : null}

        {section === 'search' ? (
          <section className={styles.section} data-testid="gk-settings-section-search">
            <header className={styles.sectionHeader}>
              <h1 className={styles.heading}>{t('settings.search.heading')}</h1>
              <p className={styles.lead}>{t('settings.search.desc')}</p>
            </header>

            <div className={styles.card}>
              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.index.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.index.desc')}</span>
                </div>
                <button
                  type="button"
                  className={styles.actionButton}
                  disabled={refreshingIndex}
                  data-testid="gk-settings-refresh-index"
                  onClick={() => {
                    void handleRefreshIndex();
                  }}
                >
                  {refreshingIndex ? t('settings.index.running') : t('settings.index.action')}
                </button>
              </div>

              <div className={styles.row}>
                <div className={styles.rowInfo}>
                  <span className={styles.rowLabel}>{t('settings.frecency.label')}</span>
                  <span className={styles.rowDesc}>{t('settings.frecency.desc')}</span>
                </div>
                <button
                  type="button"
                  className={styles.actionButton}
                  data-testid="gk-settings-reset-frecency"
                  onClick={() => {
                    void handleResetFrecency();
                  }}
                >
                  {t('settings.frecency.action')}
                </button>
              </div>
            </div>

            <div className={styles.card}>
              <div className={styles.rowColumn}>
                <span className={styles.rowLabel}>{t('settings.triggers.heading')}</span>
                <div className={styles.triggerList}>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKey}>App</span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.apps')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKey}>? …</span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.web')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKey}>= …</span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.calc')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKey}>&gt; …</span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.commands')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKey}>f …</span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.files')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKeyWrap}>
                      <KeycapGroup shortcut="Ctrl+K" />
                    </span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.actions')}</span>
                  </div>
                  <div className={styles.triggerRow}>
                    <span className={styles.triggerKeyWrap}>
                      <KeycapGroup shortcut="Ctrl+," />
                    </span>
                    <span className={styles.triggerDesc}>{t('settings.triggers.settings')}</span>
                  </div>
                </div>
              </div>
            </div>
          </section>
        ) : null}

        {section === 'about' ? (
          <section className={styles.section} data-testid="gk-settings-section-about">
            <header className={styles.sectionHeader}>
              <h1 className={styles.heading}>{t('settings.about.heading')}</h1>
              <p className={styles.lead}>{t('settings.about.desc')}</p>
            </header>

            <div className={styles.card}>
              <div className={styles.row}>
                <span className={styles.rowLabel}>{t('settings.about.version')}</span>
                <span className={styles.versionTag}>Glaykuku v{settings.appVersion}</span>
              </div>
              <div className={styles.rowColumn}>
                <div className={styles.badgeRow}>
                  <span className={styles.pillBadge}>{t('settings.about.badgeLocal')}</span>
                  <span className={styles.pillBadge}>{t('settings.about.badgeNoTelemetry')}</span>
                  <span className={styles.pillBadge}>{t('settings.about.badgePerUser')}</span>
                  <span className={styles.pillBadge}>{t('settings.about.badgeNative')}</span>
                </div>
                <span className={styles.rowDesc}>{t('settings.about.privacy')}</span>
              </div>
            </div>
          </section>
        ) : null}

        {statusMessage ? (
          <div
            role="status"
            data-testid="gk-settings-status"
            className={`${styles.statusBanner ?? ''} ${
              statusMessage.kind === 'error'
                ? (styles.statusError ?? '')
                : (styles.statusSuccess ?? '')
            }`.trim()}
          >
            {statusMessage.text}
          </div>
        ) : null}
      </main>
    </div>
  );
}

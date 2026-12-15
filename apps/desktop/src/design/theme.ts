import { useEffect, useRef } from 'react';
import { events, getAppearance, type AppearanceState } from '../ipc/client';

export type ThemeMode = 'dark' | 'light';
export type ThemePreference = 'system' | 'dark' | 'light';

const DARK_SURFACE_HEX = '#1C1D22';
const LIGHT_SURFACE_HEX = '#F4F6FA';
const DEFAULT_DARK_ACCENT = '#60CDFF';
const DEFAULT_LIGHT_ACCENT = '#005FB8';
export const MIN_WCAG_AA_CONTRAST = 4.5;

interface Rgb {
  r: number;
  g: number;
  b: number;
}

export function parseHexRgb(hex: string): Rgb | null {
  const cleaned = hex.trim().replace(/^#/, '');
  if (!/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return null;
  }
  return {
    r: Number.parseInt(cleaned.slice(0, 2), 16),
    g: Number.parseInt(cleaned.slice(2, 4), 16),
    b: Number.parseInt(cleaned.slice(4, 6), 16),
  };
}

function rgbToHex({ r, g, b }: Rgb): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${clamp(r).toString(16).padStart(2, '0')}${clamp(g).toString(16).padStart(2, '0')}${clamp(b).toString(16).padStart(2, '0')}`.toUpperCase();
}

function channelLuminance(byte: number): number {
  const srgb = byte / 255;
  return srgb <= 0.03928 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
}

/**
 * Computes WCAG 2.1 relative luminance (`0.0..=1.0`).
 */
export function relativeLuminance(rgb: Rgb): number {
  return (
    0.2126 * channelLuminance(rgb.r) +
    0.7152 * channelLuminance(rgb.g) +
    0.0722 * channelLuminance(rgb.b)
  );
}

/**
 * Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between two `#RRGGBB` colors.
 */
export function contrastRatio(hexA: string, hexB: string): number {
  const a = parseHexRgb(hexA);
  const b = parseHexRgb(hexB);
  if (!a || !b) {
    return 1;
  }
  const lumA = relativeLuminance(a);
  const lumB = relativeLuminance(b);
  const lighter = Math.max(lumA, lumB);
  const darker = Math.min(lumA, lumB);
  return (lighter + 0.05) / (darker + 0.05);
}

/**
 * Adjusts a system accent color so it guarantees at least `4.5:1` WCAG AA contrast against the
 * active theme's bar surface (`#1C1D22` in dark mode, `#F4F6FA` in light mode).
 */
export function resolveReadableAccent(accentHex: string, theme: ThemeMode): string {
  const base = parseHexRgb(accentHex);
  if (!base) {
    return theme === 'light' ? DEFAULT_LIGHT_ACCENT : DEFAULT_DARK_ACCENT;
  }
  const surface = theme === 'light' ? LIGHT_SURFACE_HEX : DARK_SURFACE_HEX;
  if (contrastRatio(accentHex, surface) >= MIN_WCAG_AA_CONTRAST) {
    return rgbToHex(base);
  }

  // Iteratively darken in light theme (AccentDark1/2) or lighten in dark theme until >= 4.5:1.
  let current = { ...base };
  for (let step = 0; step < 30; step += 1) {
    current =
      theme === 'light'
        ? { r: current.r * 0.88, g: current.g * 0.88, b: current.b * 0.88 }
        : {
            r: current.r + (255 - current.r) * 0.14,
            g: current.g + (255 - current.g) * 0.14,
            b: current.b + (255 - current.b) * 0.14,
          };
    const candidate = rgbToHex(current);
    if (contrastRatio(candidate, surface) >= MIN_WCAG_AA_CONTRAST) {
      return candidate;
    }
  }
  return theme === 'light' ? DEFAULT_LIGHT_ACCENT : DEFAULT_DARK_ACCENT;
}

/**
 * Applies a backend [`AppearanceState`] snapshot to `document.documentElement`,
 * honoring an explicit user theme override (`'dark'` | `'light'`) when set.
 */
export function applyAppearanceToDocument(
  appearance: AppearanceState,
  root: HTMLElement = document.documentElement,
  themePreference: ThemePreference = 'system',
): void {
  const theme: ThemeMode =
    themePreference === 'light' || themePreference === 'dark'
      ? themePreference
      : appearance.theme === 'light'
        ? 'light'
        : 'dark';
  root.dataset['theme'] = theme;
  root.dataset['backdrop'] = appearance.backdropKind;
  root.dataset['reducedTransparency'] = String(
    !appearance.transparencyEnabled || appearance.remoteSession || appearance.batterySaver,
  );
  root.dataset['highContrast'] = String(appearance.highContrast);
  root.dataset['reducedMotion'] = String(appearance.reducedMotion);

  if (!appearance.highContrast) {
    const readableAccent = resolveReadableAccent(appearance.accentHex, theme);
    root.style.setProperty('--gk-accent', readableAccent);
  } else {
    root.style.removeProperty('--gk-accent');
  }
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/**
 * Subscribes to Windows appearance updates and syncs initial theme, accent, and degradation flags.
 */
export function useSystemAppearance(themePreference: ThemePreference = 'system'): void {
  const prefRef = useRef<ThemePreference>(themePreference);
  const lastAppearanceRef = useRef<AppearanceState | null>(null);
  prefRef.current = themePreference;

  useEffect(() => {
    if (lastAppearanceRef.current) {
      applyAppearanceToDocument(
        lastAppearanceRef.current,
        document.documentElement,
        themePreference,
      );
    } else if (themePreference === 'dark' || themePreference === 'light') {
      document.documentElement.dataset['theme'] = themePreference;
    }
  }, [themePreference]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }

    const controller = new AbortController();
    const { signal } = controller;
    let unlisten: (() => void) | null = null;

    const init = async () => {
      const initial = await getAppearance();
      if (!signal.aborted) {
        lastAppearanceRef.current = initial;
        applyAppearanceToDocument(initial, document.documentElement, prefRef.current);
      }
      const stop = await events.appearanceState.listen((event) => {
        if (!signal.aborted) {
          lastAppearanceRef.current = event.payload;
          applyAppearanceToDocument(event.payload, document.documentElement, prefRef.current);
        }
      });
      if (signal.aborted) {
        stop();
      } else {
        unlisten = stop;
      }
    };

    void init().catch(() => {
      // Non-Tauri environment fallback.
    });

    return () => {
      controller.abort();
      unlisten?.();
    };
  }, []);
}

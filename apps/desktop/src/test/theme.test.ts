import { describe, expect, it } from 'vitest';
import {
  applyAppearanceToDocument,
  contrastRatio,
  MIN_WCAG_AA_CONTRAST,
  resolveReadableAccent,
} from '../design/theme';

describe('theme & accent WCAG contrast enforcement', () => {
  it('ensures accent colors meet >= 4.5:1 contrast on both dark and light bar surfaces', () => {
    const lightSurface = '#F4F6FA';
    const darkSurface = '#1C1D22';

    for (const rawAccent of ['#60CDFF', '#FFFF00', '#005FB8', '#223344', '#FF5599', '#10B981']) {
      const lightAccent = resolveReadableAccent(rawAccent, 'light');
      const darkAccent = resolveReadableAccent(rawAccent, 'dark');

      expect(contrastRatio(lightAccent, lightSurface)).toBeGreaterThanOrEqual(MIN_WCAG_AA_CONTRAST);
      expect(contrastRatio(darkAccent, darkSurface)).toBeGreaterThanOrEqual(MIN_WCAG_AA_CONTRAST);
    }
  });

  it('applies theme, backdrop, degradation flags, and accent CSS custom property to document root', () => {
    const root = document.createElement('html');
    applyAppearanceToDocument(
      {
        theme: 'light',
        accentHex: '#60CDFF',
        backdropKind: 'solid',
        transparencyEnabled: false,
        highContrast: false,
        remoteSession: false,
        batterySaver: true,
        reducedMotion: true,
      },
      root,
    );

    expect(root.dataset['theme']).toBe('light');
    expect(root.dataset['backdrop']).toBe('solid');
    expect(root.dataset['reducedTransparency']).toBe('true');
    expect(root.dataset['highContrast']).toBe('false');
    expect(root.dataset['reducedMotion']).toBe('true');
    const appliedAccent = root.style.getPropertyValue('--gk-accent');
    expect(contrastRatio(appliedAccent, '#F4F6FA')).toBeGreaterThanOrEqual(MIN_WCAG_AA_CONTRAST);
  });
});

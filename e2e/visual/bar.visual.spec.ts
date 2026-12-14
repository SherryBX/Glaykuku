import { expect, test, type Page } from '@playwright/test';

const DETERMINISTIC_AVATAR_SVG =
  'data:image/svg+xml;utf8,' +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 68 68">
      <defs>
        <radialGradient id="orb" cx="32%" cy="26%" r="74%">
          <stop offset="0%" stop-color="#3a3a42"/>
          <stop offset="55%" stop-color="#1e1e23"/>
          <stop offset="100%" stop-color="#111114"/>
        </radialGradient>
      </defs>
      <rect width="68" height="68" fill="url(#orb)"/>
      <circle cx="34" cy="34" r="18" fill="none" stroke="#ffffff" stroke-opacity="0.22" stroke-width="1.5"/>
      <path d="M34 15 38.2 29.8 53 34 38.2 38.2 34 53 29.8 38.2 15 34 29.8 29.8Z" fill="#f5f5f7" fill-opacity="0.92"/>
    </svg>`,
  );

interface VisualAppearanceOptions {
  theme: 'dark' | 'light';
  backdropKind: 'snapshot' | 'solid' | 'dwm';
  highContrast?: boolean;
  transparencyEnabled?: boolean;
  lightWallpaper?: boolean;
  holdLoading?: boolean;
  mockResults?: Array<Record<string, unknown>>;
}

async function mountVisualStage(page: Page, opts: VisualAppearanceOptions): Promise<void> {
  await page.addInitScript(
    (init) => {
      const callbacks = new Map<number, (event: unknown) => void>();
      const listeners = new Map<string, Array<{ id: number; handler: (e: unknown) => void }>>();
      let nextId = 1;
      const emitEvent = (eventName: string, payload: unknown) => {
        const list = listeners.get(eventName) ?? [];
        for (const item of list) {
          item.handler({ event: eventName, id: item.id, payload });
        }
      };
      (window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
        unregisterListener: () => undefined,
      };
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        transformCallback: (fn: (event: unknown) => void) => {
          const id = nextId++;
          callbacks.set(id, fn);
          return id;
        },
        unregisterCallback: (id: number) => {
          callbacks.delete(id);
        },
        invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
          if (cmd === 'get_appearance') {
            return {
              theme: init.theme,
              accentHex: init.theme === 'light' ? '#005fb8' : '#60cdff',
              backdropKind: init.backdropKind,
              transparencyEnabled: init.transparencyEnabled,
              highContrast: init.highContrast,
              remoteSession: false,
              batterySaver: false,
              reducedMotion: true,
            };
          }
          if (cmd === 'plugin:event|listen') {
            const eventName = String(args['event']);
            const handlerId = Number(args['handler']);
            const fn = callbacks.get(handlerId);
            if (fn) {
              const bucket = listeners.get(eventName) ?? [];
              bucket.push({ id: handlerId, handler: fn });
              listeners.set(eventName, bucket);
            }
            return handlerId;
          }
          if (cmd === 'query') {
            const seq = Number(args['seq'] ?? 0);
            if (!init.holdLoading) {
              emitEvent('query-results', {
                seq,
                items: init.mockResults,
                done: true,
              });
            }
            return null;
          }
          return null;
        },
      };
    },
    {
      theme: opts.theme,
      backdropKind: opts.backdropKind,
      highContrast: opts.highContrast ?? false,
      transparencyEnabled: opts.transparencyEnabled ?? opts.backdropKind !== 'solid',
      holdLoading: opts.holdLoading ?? false,
      mockResults: opts.mockResults ?? [],
    },
  );

  await page.goto('/', { waitUntil: 'domcontentloaded' });
  await page.getByTestId('gk-bar').waitFor({ state: 'visible' });
  await page.evaluate(async () => {
    await document.fonts.ready;
  });

  await page.evaluate(
    ({ isLightWallpaper, avatarSrc, theme, backdropKind, highContrast, transparencyEnabled }) => {
      document.documentElement.dataset['theme'] = theme;
      document.documentElement.dataset['backdrop'] = backdropKind;
      document.documentElement.dataset['highContrast'] = highContrast ? 'true' : 'false';
      document.documentElement.dataset['reducedTransparency'] = transparencyEnabled
        ? 'false'
        : 'true';
      document.documentElement.dataset['reducedMotion'] = 'true';

      const canvas = document.createElement('canvas');
      canvas.id = 'gk-visual-wallpaper';
      canvas.width = 760;
      canvas.height = 136;
      canvas.style.cssText =
        'position:fixed;inset:0;width:100%;height:100%;z-index:-1;pointer-events:none;display:block;';
      document.body.prepend(canvas);

      const ctx = canvas.getContext('2d');
      if (ctx) {
        const W = canvas.width;
        const H = canvas.height;
        const base = ctx.createLinearGradient(0, 0, W, H);
        if (isLightWallpaper) {
          base.addColorStop(0, '#dbeafe');
          base.addColorStop(0.5, '#bfdbfe');
          base.addColorStop(1, '#e0e7ff');
        } else {
          base.addColorStop(0, '#070b1e');
          base.addColorStop(0.45, '#0b1942');
          base.addColorStop(1, '#040917');
        }
        ctx.fillStyle = base;
        ctx.fillRect(0, 0, W, H);

        const blooms = isLightWallpaper
          ? [
              {
                x: W * 0.25,
                y: H * 0.3,
                r: 260,
                c0: 'rgba(59,130,246,0.35)',
                c1: 'rgba(59,130,246,0)',
              },
              {
                x: W * 0.68,
                y: H * 0.5,
                r: 300,
                c0: 'rgba(14,165,233,0.32)',
                c1: 'rgba(14,165,233,0)',
              },
            ]
          : [
              {
                x: W * 0.26,
                y: H * 0.22,
                r: 320,
                c0: 'rgba(67,56,202,0.62)',
                c1: 'rgba(67,56,202,0)',
              },
              {
                x: W * 0.64,
                y: H * 0.48,
                r: 360,
                c0: 'rgba(14,165,233,0.52)',
                c1: 'rgba(14,165,233,0)',
              },
              {
                x: W * 0.45,
                y: H * 0.65,
                r: 280,
                c0: 'rgba(37,99,235,0.56)',
                c1: 'rgba(37,99,235,0)',
              },
            ];
        for (const b of blooms) {
          const g = ctx.createRadialGradient(b.x, b.y, 0, b.x, b.y, b.r);
          g.addColorStop(0, b.c0);
          g.addColorStop(1, b.c1);
          ctx.fillStyle = g;
          ctx.fillRect(0, 0, W, H);
        }
      }

      const btn = document.querySelector('[data-testid="gk-avatar"]');
      if (btn) {
        btn.innerHTML = `<img src="${avatarSrc}" alt="Avatar" style="display:block;width:100%;height:100%;border-radius:50%;object-fit:cover;border:0;outline:none;box-shadow:none;" />`;
      }
    },
    {
      isLightWallpaper: opts.lightWallpaper ?? opts.theme === 'light',
      avatarSrc: DETERMINISTIC_AVATAR_SVG,
      theme: opts.theme,
      backdropKind: opts.backdropKind,
      highContrast: opts.highContrast ?? false,
      transparencyEnabled: opts.transparencyEnabled ?? opts.backdropKind !== 'solid',
    },
  );
}

async function assertDesignSpecGeometry(page: Page): Promise<void> {
  const bar = page.getByTestId('gk-bar');
  const box = await bar.boundingBox();
  expect(box).not.toBeNull();
  expect(Math.abs((box?.width ?? 0) - 680)).toBeLessThanOrEqual(0.5);
  expect(Math.abs((box?.height ?? 0) - 56)).toBeLessThanOrEqual(0.5);

  const barRadius = await bar.evaluate((el) => getComputedStyle(el).borderRadius);
  expect(barRadius).toBe('16px');

  const avatar = page.getByTestId('gk-avatar');
  const avatarBox = await avatar.boundingBox();
  expect(avatarBox).not.toBeNull();
  expect(Math.abs((avatarBox?.width ?? 0) - 34)).toBeLessThanOrEqual(0.5);
  expect(Math.abs((avatarBox?.height ?? 0) - 34)).toBeLessThanOrEqual(0.5);

  const avatarStyles = await avatar.evaluate((el) => {
    const cs = getComputedStyle(el);
    return {
      borderTopWidth: cs.borderTopWidth,
      borderRadius: cs.borderRadius,
      boxShadow: cs.boxShadow,
      outlineStyle: cs.outlineStyle,
    };
  });
  expect(avatarStyles.borderTopWidth).toBe('0px');
  expect(avatarStyles.borderRadius).toBe('50%');
  expect(avatarStyles.boxShadow).toBe('none');
  expect(avatarStyles.outlineStyle).toBe('none');

  // Idle single-row invariant: no expanded flyout rendered
  await expect(page.getByTestId('gk-flyout-slot')).toHaveCount(0);
}

test.describe('M02 Visual Regression Baselines (12px Single-Row Bar)', () => {
  test('idle dark glass bar (100%)', async ({ page }) => {
    await mountVisualStage(page, { theme: 'dark', backdropKind: 'snapshot' });
    await assertDesignSpecGeometry(page);
    await expect(page).toHaveScreenshot('idle-dark.png');
  });

  test('idle light glass bar (100%)', async ({ page }) => {
    await mountVisualStage(page, { theme: 'light', backdropKind: 'snapshot' });
    await assertDesignSpecGeometry(page);
    await expect(page).toHaveScreenshot('idle-light.png');
  });

  test('solid fallback mode (transparency disabled)', async ({ page }) => {
    await mountVisualStage(page, {
      theme: 'dark',
      backdropKind: 'solid',
      transparencyEnabled: false,
    });
    await assertDesignSpecGeometry(page);
    await expect(page).toHaveScreenshot('solid-fallback.png');
  });

  test('high contrast forced-colors mode', async ({ page }) => {
    await page.emulateMedia({ forcedColors: 'active' });
    await mountVisualStage(page, {
      theme: 'dark',
      backdropKind: 'solid',
      highContrast: true,
      transparencyEnabled: false,
    });
    await assertDesignSpecGeometry(page);
    await expect(page).toHaveScreenshot('high-contrast.png');
  });

  test('mixed CJK and long English query never crowds 34px avatar', async ({ page }) => {
    await mountVisualStage(page, { theme: 'dark', backdropKind: 'snapshot' });
    await page
      .getByRole('combobox')
      .fill('打开 Visual Studio Code — 验证长文本与中英混排绝不挤压右侧 34px 圆形头像');
    await assertDesignSpecGeometry(page);
    await expect(page).toHaveScreenshot('mixed-cjk-long-query.png');
  });

  test.describe('200% HiDPI scaling', () => {
    test.use({ deviceScaleFactor: 2 });

    test('idle dark glass bar (200%)', async ({ page }) => {
      await mountVisualStage(page, { theme: 'dark', backdropKind: 'snapshot' });
      await assertDesignSpecGeometry(page);
      await expect(page).toHaveScreenshot('idle-dark-2x.png', { scale: 'device' });
    });
  });

  test.describe('M03 Inline Chip, Ghost Completion, Loading & ActionFlyout Baselines', () => {
    const sampleResults = [
      {
        id: 'mock:vscode',
        providerId: 'mock',
        title: 'Visual Studio Code',
        subtitle: '应用',
        icon: { kind: 'builtin', name: 'code' },
        score: 0.96,
        completion: 'Visual Studio Code',
        matchIndices: [0, 1, 2, 3, 4, 5, 7],
        actions: [
          { id: 'open', title: '打开', shortcut: 'Enter' },
          { id: 'reveal', title: '打开所在位置', shortcut: 'Ctrl+Enter' },
          { id: 'uninstall', title: '卸载应用', dangerous: true },
        ],
      },
      {
        id: 'mock:wechat',
        providerId: 'mock',
        title: '微信',
        subtitle: '应用',
        icon: { kind: 'builtin', name: 'message' },
        score: 0.9,
        actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
      },
    ];

    test('inline chip with ghost completion (single-row)', async ({ page }) => {
      await mountVisualStage(page, {
        theme: 'dark',
        backdropKind: 'snapshot',
        mockResults: sampleResults,
      });
      await page.getByRole('combobox').fill('Visual S');
      await expect(page.getByTestId('gk-inline-chip')).toBeVisible();
      await expect(page.getByTestId('gk-ghost-completion')).toBeVisible();
      await assertDesignSpecGeometry(page);
      await expect(page).toHaveScreenshot('inline-chip-with-ghost.png');
    });

    test('inline no-results fallback hint', async ({ page }) => {
      await mountVisualStage(page, {
        theme: 'dark',
        backdropKind: 'snapshot',
        mockResults: [],
      });
      await page.getByRole('combobox').fill('notfoundxyz');
      await expect(page.getByTestId('gk-inline-no-results')).toBeVisible();
      await assertDesignSpecGeometry(page);
      await expect(page).toHaveScreenshot('inline-no-results.png');
    });

    test('loading spinner replaces search icon while slow provider runs', async ({ page }) => {
      await mountVisualStage(page, {
        theme: 'dark',
        backdropKind: 'snapshot',
        holdLoading: true,
      });
      await page.getByRole('combobox').fill('slowquery');
      await expect(page.getByTestId('gk-search-loading')).toBeVisible();
      await assertDesignSpecGeometry(page);
      await expect(page).toHaveScreenshot('inline-loading-spinner.png');
    });

    test('on-demand 12px ActionFlyout opened via Ctrl+K', async ({ page }) => {
      await page.setViewportSize({ width: 760, height: 320 });
      await mountVisualStage(page, {
        theme: 'dark',
        backdropKind: 'snapshot',
        mockResults: sampleResults,
      });
      const input = page.getByRole('combobox');
      await input.fill('Visual S');
      await expect(page.getByTestId('gk-inline-chip')).toBeVisible();
      await input.press('Control+k');
      await expect(page.getByTestId('gk-action-flyout')).toBeVisible();
      await expect(page).toHaveScreenshot('action-flyout-open.png');
    });

    test('opt-in 12px Panel Mode toggled via AvatarMenu', async ({ page }) => {
      await page.setViewportSize({ width: 760, height: 320 });
      await mountVisualStage(page, {
        theme: 'dark',
        backdropKind: 'snapshot',
        mockResults: sampleResults,
      });
      await page.getByTestId('gk-avatar').click();
      await expect(page.getByTestId('gk-avatar-menu')).toBeVisible();
      await page.getByTestId('gk-avatar-menu-mode').click();
      await page.getByRole('combobox').fill('Visual S');
      await expect(page.getByTestId('gk-result-panel')).toBeVisible();
      await expect(page).toHaveScreenshot('panel-mode-open.png');
    });

    test('light iOS crystal frosted glass panel mode', async ({ page }) => {
      await page.setViewportSize({ width: 760, height: 320 });
      await mountVisualStage(page, {
        theme: 'light',
        backdropKind: 'snapshot',
        mockResults: sampleResults,
      });
      await page.getByTestId('gk-avatar').click();
      await expect(page.getByTestId('gk-avatar-menu')).toBeVisible();
      await page.getByTestId('gk-avatar-menu-mode').click();
      await page.getByRole('combobox').fill('Visual S');
      await expect(page.getByTestId('gk-result-panel')).toBeVisible();
      await expect(page).toHaveScreenshot('panel-mode-light.png');
    });
  });
});

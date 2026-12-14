import { expect, test } from '@playwright/test';

declare global {
  interface Window {
    __gkQueryMock?: {
      invokes: Array<{ cmd: string; args: unknown }>;
      frecencyLog: Array<{ prefix: string; itemId: string }>;
      emitEvent: (name: string, payload: unknown) => void;
    };
  }
}

const DEMO_CATALOG = [
  {
    id: 'mock:vscode',
    providerId: 'mock',
    title: 'Visual Studio Code',
    subtitle: '应用 · 代码编辑器',
    icon: { kind: 'builtin', name: 'code' },
    score: 0.96,
    completion: 'Visual Studio Code',
    actions: [
      { id: 'open', title: '打开', shortcut: 'Enter' },
      { id: 'reveal', title: '打开所在位置', shortcut: 'Ctrl+Enter' },
    ],
  },
  {
    id: 'mock:wechat',
    providerId: 'mock',
    title: '微信',
    subtitle: '应用 · 即时通讯',
    icon: { kind: 'builtin', name: 'message' },
    score: 0.95,
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  },
  {
    id: 'mock:netease',
    providerId: 'mock',
    title: '网易云音乐',
    subtitle: '应用 · 音乐播放器',
    icon: { kind: 'builtin', name: 'music' },
    score: 0.92,
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  },
  {
    id: 'mock:calc',
    providerId: 'mock',
    title: '计算器',
    subtitle: '系统工具',
    icon: { kind: 'builtin', name: 'calculator' },
    score: 0.9,
    actions: [{ id: 'open', title: '打开', shortcut: 'Enter' }],
  },
];

test.describe('M03 Query, Execution, Frecency & 200-Query Latency Benchmark', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript((catalog) => {
      const listeners = new Map<string, Array<{ id: number; handler: (e: unknown) => void }>>();
      let nextId = 1;
      const callbacks = new Map<number, (event: unknown) => void>();
      const invokes: Array<{ cmd: string; args: unknown }> = [];
      const frecencyLog: Array<{ prefix: string; itemId: string }> = [];

      const emitEvent = (eventName: string, payload: unknown) => {
        const list = listeners.get(eventName) ?? [];
        for (const item of list) {
          item.handler({ event: eventName, id: item.id, payload });
        }
      };

      window.__gkQueryMock = { invokes, frecencyLog, emitEvent };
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
          invokes.push({ cmd, args });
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
          if (cmd === 'plugin:event|unlisten') {
            return null;
          }
          if (cmd === 'query') {
            const text = String(args['text'] ?? '')
              .trim()
              .toLowerCase();
            const seq = Number(args['seq'] ?? 0);
            const matched = catalog.filter(
              (item) =>
                item.title.toLowerCase().includes(text) ||
                (text === 'wx' && item.id === 'mock:wechat') ||
                (text === 'vsc' && item.id === 'mock:vscode') ||
                (text === 'wyy' && item.id === 'mock:netease') ||
                (text === 'jsq' && item.id === 'mock:calc'),
            );
            const items = matched.length > 0 ? matched : [catalog[seq % catalog.length]];
            emitEvent('query-results', { seq, items, done: true });
            return null;
          }
          if (cmd === 'execute') {
            const itemId = String(args['itemId'] ?? '');
            const prefix = String(args['queryPrefix'] ?? '');
            if (prefix) {
              frecencyLog.push({ prefix, itemId });
            }
            return { hide: true, restoreFocus: false };
          }
          if (cmd === 'hide_bar') {
            emitEvent('bar-hidden', { reason: args['reason'] ?? 'executed' });
            return null;
          }
          return null;
        },
      };
    }, DEMO_CATALOG);
  });

  test('M03-14 E2E: type -> inline chip renders -> Enter executes -> hides bar & records frecency', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByTestId('gk-bar').waitFor({ state: 'visible' });

    const input = page.getByRole('combobox');
    await input.fill('vsc');
    await expect(page.getByTestId('gk-inline-chip-title')).toHaveText('Visual Studio Code');

    // Ctrl+K opens ActionFlyout, Esc closes without hiding bar
    await input.press('Control+k');
    await expect(page.getByTestId('gk-action-flyout')).toBeVisible();
    await input.press('Escape');
    await expect(page.getByTestId('gk-action-flyout')).toHaveCount(0);

    // Press Enter to execute primary action -> hides bar and records frecency for prefix "vsc"
    await input.press('Enter');
    await page.waitForFunction(
      () => (window.__gkQueryMock?.invokes.filter((e) => e.cmd === 'hide_bar').length ?? 0) >= 1,
      null,
      { timeout: 1_000 },
    );

    const frecency = await page.evaluate(() => window.__gkQueryMock?.frecencyLog ?? []);
    expect(frecency).toEqual([{ prefix: 'vsc', itemId: 'mock:vscode' }]);
  });

  test('M03-20 Perf: 200 mixed queries (including Pinyin) render within <= 16ms P95 frontend budget', async ({
    page,
  }) => {
    await page.goto('/');
    await page.getByTestId('gk-bar').waitFor({ state: 'visible' });

    const stats = await page.evaluate(async () => {
      const queries = ['vsc', 'wx', 'wyy', 'jsq', 'vis', 'code', '微信', '计算器'];
      const input = document.querySelector<HTMLInputElement>('input[role="combobox"]');
      if (!input) {
        throw new Error('combobox input not found');
      }
      const nativeValueSetter = Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        'value',
      )?.set;
      if (!nativeValueSetter) {
        throw new Error('input value setter not found');
      }

      const samples: number[] = [];
      for (let i = 0; i < 200; i++) {
        const q = `${queries[i % queries.length] ?? 'vsc'}`;
        const t0 = performance.now();
        nativeValueSetter.call(input, q);
        input.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise<void>((resolve) => {
          requestAnimationFrame(() => {
            resolve();
          });
        });
        samples.push(performance.now() - t0);
      }

      samples.sort((a, b) => a - b);
      const pct = (p: number) =>
        samples[Math.min(samples.length - 1, Math.floor((samples.length - 1) * p))] ?? 0;
      return {
        count: samples.length,
        p50: Number(pct(0.5).toFixed(2)),
        p95: Number(pct(0.95).toFixed(2)),
        max: Number((samples[samples.length - 1] ?? 0).toFixed(2)),
      };
    });

    console.log(
      `[M03-20 Frontend 200-query rAF latency] count=${String(stats.count)} P50=${String(stats.p50)}ms P95=${String(stats.p95)}ms max=${String(stats.max)}ms`,
    );
    expect(stats.count).toBe(200);
    expect(stats.p50).toBeLessThanOrEqual(16);
    expect(stats.p95).toBeLessThanOrEqual(16);
  });
});

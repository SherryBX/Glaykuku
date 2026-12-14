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
      // Every consecutive pair resolves to a distinct candidate title so all 200 iterations
      // trigger genuine Zustand updates, React reconciliation, InlineChip remounts, and Blink layout.
      const queryPairs: Array<[string, string]> = [
        ['vsc', 'Visual Studio Code'],
        ['wx', '微信'],
        ['wyy', '网易云音乐'],
        ['jsq', '计算器'],
        ['vis', 'Visual Studio Code'],
        ['微信', '微信'],
        ['code', 'Visual Studio Code'],
        ['计算器', '计算器'],
      ];
      const input = document.querySelector<HTMLInputElement>('input[role="combobox"]');
      const bar = document.querySelector<HTMLElement>('[data-testid="gk-bar"]');
      if (!input || !bar) {
        throw new Error('combobox input or bar container not found');
      }
      const nativeValueSetter = Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        'value',
      )?.set;
      if (!nativeValueSetter) {
        throw new Error('input value setter not found');
      }

      // Measure host display VSync interval (60Hz CI = ~16.67ms, 240Hz desktop = ~4.17ms)
      // so we can separate actual JS+React+DOM+layout compute latency from fixed VSync wait.
      const frameTimes: number[] = [];
      let prevTs = 0;
      for (let f = 0; f < 10; f++) {
        const ts = await new Promise<number>((resolve) => {
          requestAnimationFrame((now) => {
            resolve(now);
          });
        });
        if (prevTs > 0) {
          frameTimes.push(ts - prevTs);
        }
        prevTs = ts;
      }
      frameTimes.sort((a, b) => a - b);
      const vsyncMs = frameTimes[Math.floor(frameTimes.length / 2)] ?? 16.67;

      const waitForChipTitle = (expected: string): Promise<HTMLElement> =>
        new Promise<HTMLElement>((resolve) => {
          const check = (): HTMLElement | null => {
            const el = document.querySelector<HTMLElement>('[data-testid="gk-inline-chip-title"]');
            return el && el.textContent === expected ? el : null;
          };
          const existing = check();
          if (existing) {
            resolve(existing);
            return;
          }
          const observer = new MutationObserver(() => {
            const matched = check();
            if (matched) {
              observer.disconnect();
              resolve(matched);
            }
          });
          observer.observe(bar, { childList: true, subtree: true, characterData: true });
        });

      const domSamples: number[] = [];
      const rafSamples: number[] = [];
      for (let i = 0; i < 200; i++) {
        const [q, expectedTitle] = queryPairs[i % queryPairs.length] ?? [
          'vsc',
          'Visual Studio Code',
        ];
        performance.clearMarks();
        performance.clearMeasures();
        performance.mark('gk-query-start');
        const domReadyPromise = waitForChipTitle(expectedTitle);
        nativeValueSetter.call(input, q);
        input.dispatchEvent(new Event('input', { bubbles: true }));

        const chipTitleEl = await domReadyPromise;
        // Force style & layout resolution synchronously to include Blink reflow cost.
        void chipTitleEl.getBoundingClientRect();
        performance.mark('gk-query-dom');
        const domMeasure = performance.measure('gk-query-dom-ms', 'gk-query-start', 'gk-query-dom');
        domSamples.push(domMeasure.duration);

        // Wait for the browser paint frame so every query completes a full render cycle.
        await new Promise<void>((resolve) => {
          requestAnimationFrame(() => {
            resolve();
          });
        });
        performance.mark('gk-query-raf');
        const rafMeasure = performance.measure('gk-query-raf-ms', 'gk-query-start', 'gk-query-raf');
        rafSamples.push(rafMeasure.duration);
      }

      domSamples.sort((a, b) => a - b);
      rafSamples.sort((a, b) => a - b);
      const pct = (arr: number[], p: number) =>
        arr[Math.min(arr.length - 1, Math.floor((arr.length - 1) * p))] ?? 0;

      return {
        count: domSamples.length,
        vsyncMs: Number(vsyncMs.toFixed(2)),
        p50: Number(pct(domSamples, 0.5).toFixed(2)),
        p95: Number(pct(domSamples, 0.95).toFixed(2)),
        max: Number((domSamples[domSamples.length - 1] ?? 0).toFixed(2)),
        rafP50: Number(pct(rafSamples, 0.5).toFixed(2)),
        rafP95: Number(pct(rafSamples, 0.95).toFixed(2)),
      };
    });

    console.log(
      `[M03-20 Frontend 200-query latency] count=${String(stats.count)} dom+layout P50=${String(stats.p50)}ms P95=${String(stats.p95)}ms max=${String(stats.max)}ms | rAF P50=${String(stats.rafP50)}ms P95=${String(stats.rafP95)}ms (vsync=${String(stats.vsyncMs)}ms)`,
    );
    expect(stats.count).toBe(200);
    // Strict <= 16ms keystroke-to-DOM+layout budget (independent of host VSync rate).
    expect(stats.p50).toBeLessThanOrEqual(16);
    expect(stats.p95).toBeLessThanOrEqual(16);
    // Every paint must land within 1 VSync frame (allowing 50% jitter tolerance for virtualized CI).
    expect(stats.rafP95).toBeLessThanOrEqual(Math.max(16, stats.vsyncMs * 1.5));
  });
});

import { expect, test } from '@playwright/test';

declare global {
  interface Window {
    __gkMock?: {
      invokes: Array<{ cmd: string; args: unknown }>;
      emitEvent: (name: string, payload: unknown) => void;
    };
  }
}

test.describe('M01 Bar Shell lifecycle E2E flow', () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
      const listeners = new Map<string, Array<{ id: number; handler: (e: unknown) => void }>>();
      let nextCallbackId = 1;
      const callbacks = new Map<number, (event: unknown) => void>();
      const invokes: Array<{ cmd: string; args: unknown }> = [];

      const emitEvent = (eventName: string, payload: unknown) => {
        const list = listeners.get(eventName) ?? [];
        for (const item of list) {
          item.handler({ event: eventName, id: item.id, payload });
        }
      };

      window.__gkMock = { invokes, emitEvent };

      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        transformCallback: (fn: (event: unknown) => void) => {
          const id = nextCallbackId++;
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
            const eventName = String(args['event']);
            const eventId = Number(args['eventId']);
            const bucket = listeners.get(eventName) ?? [];
            listeners.set(
              eventName,
              bucket.filter((entry) => entry.id !== eventId),
            );
            return null;
          }
          if (cmd === 'hide_bar') {
            emitEvent('bar-hidden', { reason: args['reason'] ?? 'esc' });
            return null;
          }
          if (cmd === 'bar_ready' || cmd === 'report_bar_focused') {
            return null;
          }
          if (cmd === 'ping') {
            return `pong ${String(args['name'] ?? '')}`;
          }
          return null;
        },
      };
    });
  });

  test('show -> type -> Esc clears -> Esc hides -> re-show is empty and focused', async ({
    page,
  }) => {
    await page.goto('/');

    // Wait for bar_ready IPC signal from first paint
    await page.waitForFunction(() =>
      window.__gkMock?.invokes.some((entry) => entry.cmd === 'bar_ready'),
    );

    // 1. Show bar -> search input automatically gains focus
    await page.evaluate(() => {
      window.__gkMock?.emitEvent('bar-shown', {
        monitorScale: 1.0,
        backdropKind: 'snapshot',
        backdropUrl: null,
      });
    });

    const input = page.getByRole('combobox');
    await expect(input).toBeFocused();

    // 2. Type query text
    await input.fill('glaykuku');
    await expect(input).toHaveValue('glaykuku');

    // 3. First Escape clears query without hiding bar
    await input.press('Escape');
    await expect(input).toHaveValue('');
    const hidesAfterFirstEsc = await page.evaluate(
      () => window.__gkMock?.invokes.filter((entry) => entry.cmd === 'hide_bar').length ?? 0,
    );
    expect(hidesAfterFirstEsc).toBe(0);

    // 4. Second Escape hides bar with reason "esc" (after 90ms exit animation / 150ms fallback)
    await input.press('Escape');
    await page.waitForFunction(
      () => (window.__gkMock?.invokes.filter((entry) => entry.cmd === 'hide_bar').length ?? 0) >= 1,
      null,
      { timeout: 1_000 },
    );
    const hideReasons = await page.evaluate(() =>
      (window.__gkMock?.invokes ?? [])
        .filter((entry) => entry.cmd === 'hide_bar')
        .map((entry) => (entry.args as { reason?: string }).reason),
    );
    expect(hideReasons).toEqual(['esc']);

    // 5. Re-show bar -> input starts empty and focused
    await page.evaluate(() => {
      window.__gkMock?.emitEvent('bar-shown', {
        monitorScale: 1.5,
        backdropKind: 'snapshot',
        backdropUrl: null,
      });
    });
    await expect(input).toHaveValue('');
    await expect(input).toBeFocused();

    // 6. Clicking transparent outer margin (top-left corner 4,4) triggers hide_bar("blur")
    await page.mouse.click(4, 4);
    await page.waitForFunction(
      () => (window.__gkMock?.invokes.filter((entry) => entry.cmd === 'hide_bar').length ?? 0) >= 2,
      null,
      { timeout: 1_000 },
    );
    const allHideReasons = await page.evaluate(() =>
      (window.__gkMock?.invokes ?? [])
        .filter((entry) => entry.cmd === 'hide_bar')
        .map((entry) => (entry.args as { reason?: string }).reason),
    );
    expect(allHideReasons).toEqual(['esc', 'blur']);
  });
});

import { describe, expect, it, vi } from 'vitest';
import { createFrontendErrorReporter, MAX_ERROR_REPORTS_PER_MINUTE } from '../ipc/log';

describe('frontendErrorReporter', () => {
  it('enforces the 20 reports/minute rate limit and recovers after window elapses', () => {
    let clock = 1_000;
    const sender = vi.fn<
      (level: string, message: string, source: string | null, stack: string | null) => Promise<void>
    >(() => Promise.resolve());

    const reporter = createFrontendErrorReporter({
      sender,
      now: () => clock,
    });

    let accepted = 0;
    for (let i = 0; i < MAX_ERROR_REPORTS_PER_MINUTE + 5; i += 1) {
      if (reporter.report('error', `failure #${String(i)}`, 'test.ts:1')) {
        accepted += 1;
      }
    }

    expect(accepted).toBe(MAX_ERROR_REPORTS_PER_MINUTE);
    expect(sender).toHaveBeenCalledTimes(MAX_ERROR_REPORTS_PER_MINUTE);

    // Advance past 60s window and confirm reporting resumes.
    clock += 61_000;
    expect(reporter.report('warn', 'recovered')).toBe(true);
    expect(sender).toHaveBeenCalledTimes(MAX_ERROR_REPORTS_PER_MINUTE + 1);
  });

  it('captures global window error events and removes listeners on cleanup', () => {
    const sender = vi.fn<
      (level: string, message: string, source: string | null, stack: string | null) => Promise<void>
    >(() => Promise.resolve());

    const reporter = createFrontendErrorReporter({ sender });
    const uninstall = reporter.installGlobalHandlers();

    window.dispatchEvent(
      new ErrorEvent('error', {
        message: 'Simulated frontend crash',
        filename: 'BarApp.tsx',
        lineno: 42,
        colno: 7,
      }),
    );

    expect(sender).toHaveBeenCalledWith(
      'error',
      'Simulated frontend crash',
      'BarApp.tsx:42:7',
      null,
    );

    uninstall();
    sender.mockClear();

    window.dispatchEvent(new ErrorEvent('error', { message: 'After cleanup' }));
    expect(sender).not.toHaveBeenCalled();
  });
});

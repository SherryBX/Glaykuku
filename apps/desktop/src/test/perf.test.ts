import { describe, expect, it, vi } from 'vitest';
import { measureAndReportFocusLatency } from '../bar/perf';

describe('measureAndReportFocusLatency', () => {
  it('computes non-negative elapsed milliseconds and forwards to reporter', () => {
    const reporter = vi.fn<(ms: number) => Promise<void>>(() => Promise.resolve());
    const elapsed = measureAndReportFocusLatency(100, () => 104.5, reporter);

    expect(elapsed).toBe(4.5);
    expect(reporter).toHaveBeenCalledWith(4.5);
  });

  it('clamps negative clock skew to zero', () => {
    const reporter = vi.fn<(ms: number) => Promise<void>>(() => Promise.resolve());
    const elapsed = measureAndReportFocusLatency(200, () => 195, reporter);

    expect(elapsed).toBe(0);
    expect(reporter).toHaveBeenCalledWith(0);
  });
});

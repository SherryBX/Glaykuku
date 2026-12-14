import { reportBarFocused } from '../ipc/client';

export type LatencyReporter = (durationMs: number) => Promise<void>;

/**
 * Measures elapsed time between receiving `bar:shown` and the search input gaining DOM focus,
 * forwarding the local measurement to the backend ring buffer.
 */
export function measureAndReportFocusLatency(
  shownTimestampMs: number,
  getNow: () => number = () => performance.now(),
  reporter: LatencyReporter = reportBarFocused,
): number {
  const elapsed = Math.max(0, getNow() - shownTimestampMs);
  void reporter(elapsed).catch(() => {
    // Non-Tauri environment fallback.
  });
  return elapsed;
}

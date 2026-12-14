import { commands } from './client';

export const MAX_ERROR_REPORTS_PER_MINUTE = 20;
const WINDOW_MS = 60_000;

export type FrontendErrorSender = (
  level: string,
  message: string,
  source: string | null,
  stack: string | null,
) => Promise<void>;

export interface ErrorReporterOptions {
  sender?: FrontendErrorSender;
  now?: () => number;
  maxPerMinute?: number;
}

export interface ErrorReporter {
  report: (level: 'error' | 'warn', message: string, source?: string, stack?: string) => boolean;
  installGlobalHandlers: () => () => void;
}

const defaultSender: FrontendErrorSender = async (level, message, source, stack) => {
  await commands.logFrontendError(level, message, source, stack);
};

export function createFrontendErrorReporter(options: ErrorReporterOptions = {}): ErrorReporter {
  const sender = options.sender ?? defaultSender;
  const now = options.now ?? (() => Date.now());
  const maxPerMinute = options.maxPerMinute ?? MAX_ERROR_REPORTS_PER_MINUTE;
  const timestamps: number[] = [];

  const report: ErrorReporter['report'] = (level, message, source, stack) => {
    const trimmed = message.trim();
    if (trimmed.length === 0) {
      return false;
    }

    const current = now();
    while (timestamps.length > 0 && current - (timestamps[0] ?? 0) >= WINDOW_MS) {
      timestamps.shift();
    }

    if (timestamps.length >= maxPerMinute) {
      return false;
    }

    timestamps.push(current);
    void sender(level, trimmed, source ?? null, stack ?? null).catch(() => {
      // Avoid recursive error loops if IPC is unavailable.
    });
    return true;
  };

  const installGlobalHandlers: ErrorReporter['installGlobalHandlers'] = () => {
    const onError = (event: ErrorEvent) => {
      const source = event.filename
        ? `${event.filename}:${String(event.lineno)}:${String(event.colno)}`
        : undefined;
      const errObj = event.error instanceof Error ? event.error : undefined;
      report(
        'error',
        event.message || errObj?.message || 'Unhandled window error',
        source,
        errObj?.stack,
      );
    };

    const onUnhandledRejection = (event: PromiseRejectionEvent) => {
      const reason: unknown = event.reason;
      if (reason instanceof Error) {
        report(
          'error',
          reason.message || 'Unhandled promise rejection',
          'unhandledrejection',
          reason.stack,
        );
      } else {
        report('error', String(reason), 'unhandledrejection');
      }
    };

    window.addEventListener('error', onError);
    window.addEventListener('unhandledrejection', onUnhandledRejection);

    return () => {
      window.removeEventListener('error', onError);
      window.removeEventListener('unhandledrejection', onUnhandledRejection);
    };
  };

  return { report, installGlobalHandlers };
}

export const frontendErrorReporter = createFrontendErrorReporter();

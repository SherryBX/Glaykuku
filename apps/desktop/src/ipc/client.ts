import {
  commands,
  events,
  type AppError,
  type AppearanceState,
  type BarHidden,
  type BarShown,
  type HideReason,
} from '@glaykuku/ipc-types';

export {
  commands,
  events,
  type AppError,
  type AppearanceState,
  type BarHidden,
  type BarShown,
  type HideReason,
};

export function isAppError(value: unknown): value is AppError {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return typeof candidate['code'] === 'string' && typeof candidate['message'] === 'string';
}

export async function pingBackend(name: string): Promise<string> {
  return commands.ping(name);
}

export async function hideBar(reason: HideReason): Promise<void> {
  await commands.hideBar(reason);
}

export async function notifyBarReady(): Promise<void> {
  await commands.barReady();
}

export async function reportBarFocused(durationMs: number): Promise<void> {
  await commands.reportBarFocused(durationMs);
}

export async function getAppearance(): Promise<AppearanceState> {
  return commands.getAppearance();
}

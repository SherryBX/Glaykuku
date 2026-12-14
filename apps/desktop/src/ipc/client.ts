import { commands, events, type AppError, type BarShown } from '@glaykuku/ipc-types';

export { commands, events, type AppError, type BarShown };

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

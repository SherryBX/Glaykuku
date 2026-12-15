import {
  commands,
  events,
  type Action_Serialize,
  type AppError,
  type AppearanceState,
  type BarHidden,
  type BarShown,
  type DetachedViewSpec_Serialize,
  type ExecuteOutcome_Serialize,
  type HideReason,
  type IconRef,
  type QueryResults_Serialize,
  type ResultItem_Serialize,
} from '@glaykuku/ipc-types';

export type SearchAction = Action_Serialize;
export type SearchResultItem = ResultItem_Serialize;
export type QueryResultsPayload = QueryResults_Serialize;
export type ExecuteOutcome = ExecuteOutcome_Serialize;
export type DetachedViewSpec = DetachedViewSpec_Serialize;

export {
  commands,
  events,
  type AppError,
  type AppearanceState,
  type BarHidden,
  type BarShown,
  type HideReason,
  type IconRef,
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

export async function runQuery(text: string, seq: number): Promise<void> {
  await commands.query(text, seq);
}

export async function executeAction(
  itemId: string,
  actionId: string,
  queryPrefix: string | null,
): Promise<ExecuteOutcome> {
  return commands.execute(itemId, actionId, queryPrefix);
}

export async function resizeBar(logicalHeight: number): Promise<void> {
  await commands.resizeBar(logicalHeight);
}

export async function startDragBar(): Promise<void> {
  await commands.startDragBar();
}

export async function resetFrecency(): Promise<void> {
  await commands.resetFrecency();
}

export async function refreshIndex(): Promise<void> {
  await commands.refreshIndex();
}

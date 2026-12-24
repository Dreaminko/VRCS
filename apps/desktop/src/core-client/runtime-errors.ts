export interface RuntimeErrorEntry {
  message: string;
  code: string | null;
  detail?: string;
}

export interface RuntimeErrorState {
  entries: Map<string, RuntimeErrorEntry>;
  suppressedKeys: Set<string>;
}

export function createRuntimeErrorState(): RuntimeErrorState {
  return {
    entries: new Map(),
    suppressedKeys: new Set(),
  };
}

export function normalizeRuntimeErrorSource(source: string): string {
  return source.replace(/:\d+$/, "");
}

export function runtimeErrorSuppressionKey(
  source: string,
  entry: Pick<RuntimeErrorEntry, "code" | "message">,
): string {
  return JSON.stringify([
    normalizeRuntimeErrorSource(source),
    entry.code ?? "",
    entry.message.trim(),
  ]);
}

export function latestRuntimeError(state: RuntimeErrorState): RuntimeErrorEntry | null {
  return [...state.entries.values()].at(-1) ?? null;
}

export function reportRuntimeErrorEntry(
  state: RuntimeErrorState,
  source: string,
  entry: RuntimeErrorEntry,
): RuntimeErrorState {
  const key = runtimeErrorSuppressionKey(source, entry);
  if (state.suppressedKeys.has(key)) return state;
  const entries = new Map(state.entries);
  entries.delete(source);
  entries.set(source, entry);
  return { entries, suppressedKeys: state.suppressedKeys };
}

export function dismissLatestRuntimeError(state: RuntimeErrorState): RuntimeErrorState {
  const lastKey = [...state.entries.keys()].at(-1);
  if (lastKey === undefined) return state;
  const entries = new Map(state.entries);
  entries.delete(lastKey);
  return { entries, suppressedKeys: state.suppressedKeys };
}

export function suppressLatestRuntimeError(state: RuntimeErrorState): RuntimeErrorState {
  const lastEntry = [...state.entries.entries()].at(-1);
  if (lastEntry === undefined) return state;
  const [source, entry] = lastEntry;
  const suppressionKey = runtimeErrorSuppressionKey(source, entry);
  const suppressedKeys = new Set(state.suppressedKeys);
  suppressedKeys.add(suppressionKey);
  const entries = new Map<string, RuntimeErrorEntry>();
  for (const [entrySource, candidate] of state.entries) {
    if (runtimeErrorSuppressionKey(entrySource, candidate) !== suppressionKey) {
      entries.set(entrySource, candidate);
    }
  }
  return { entries, suppressedKeys };
}

export function clearRuntimeErrorSource(
  state: RuntimeErrorState,
  source: string,
): RuntimeErrorState {
  if (!state.entries.has(source)) return state;
  const entries = new Map(state.entries);
  entries.delete(source);
  return { entries, suppressedKeys: state.suppressedKeys };
}

export function clearAllRuntimeErrors(state: RuntimeErrorState): RuntimeErrorState {
  if (state.entries.size === 0) return state;
  return { entries: new Map(), suppressedKeys: state.suppressedKeys };
}

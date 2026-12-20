export type TimeFormatPreference = "system" | "12h" | "24h";
export type ResolvedTimeFormat = "12h" | "24h";

const TIME_FORMAT_STORAGE_KEY = "vrcs.timeFormat";

let storageFailed = false;
let fallbackPreference: TimeFormatPreference = "system";
const listeners = new Set<() => void>();

export function isTimeFormatPreference(value: unknown): value is TimeFormatPreference {
  return value === "system" || value === "12h" || value === "24h";
}

export function readTimeFormatPreference(): TimeFormatPreference {
  try {
    const stored = window.localStorage.getItem(TIME_FORMAT_STORAGE_KEY);
    return isTimeFormatPreference(stored) ? stored : "system";
  } catch {
    return "system";
  }
}

export function writeTimeFormatPreference(preference: TimeFormatPreference): void {
  try {
    window.localStorage.setItem(TIME_FORMAT_STORAGE_KEY, preference);
    storageFailed = false;
  } catch {
    storageFailed = true;
  }
}

export function currentTimeFormatPreference(): TimeFormatPreference {
  if (storageFailed) return fallbackPreference;
  try {
    const stored = window.localStorage.getItem(TIME_FORMAT_STORAGE_KEY);
    return isTimeFormatPreference(stored) ? stored : "system";
  } catch {
    return fallbackPreference;
  }
}

function notifyListeners(): void {
  for (const listener of listeners) listener();
}

function handleStorageChange(event: StorageEvent): void {
  if (event.key !== null && event.key !== TIME_FORMAT_STORAGE_KEY) return;
  storageFailed = false;
  fallbackPreference = readTimeFormatPreference();
  notifyListeners();
}

export function updateTimeFormatPreference(preference: TimeFormatPreference): void {
  const normalized = isTimeFormatPreference(preference) ? preference : "system";
  fallbackPreference = normalized;
  writeTimeFormatPreference(normalized);
  notifyListeners();
}

export function subscribeTimeFormatPreference(listener: () => void): () => void {
  listeners.add(listener);
  if (listeners.size === 1 && typeof window !== "undefined") {
    window.addEventListener("storage", handleStorageChange);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && typeof window !== "undefined") {
      window.removeEventListener("storage", handleStorageChange);
    }
  };
}

export function detectSystemTimeFormat(): ResolvedTimeFormat {
  try {
    return new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12
      ? "12h"
      : "24h";
  } catch {
    return "24h";
  }
}

export function resolveTimeFormat(
  preference: TimeFormatPreference,
  systemFormat?: ResolvedTimeFormat,
): ResolvedTimeFormat {
  return preference === "system" ? (systemFormat ?? detectSystemTimeFormat()) : preference;
}

export function timeFormatIntlOptions(
  preference: TimeFormatPreference = currentTimeFormatPreference(),
  systemFormat?: ResolvedTimeFormat,
): Pick<Intl.DateTimeFormatOptions, "hour12" | "hourCycle"> {
  const resolved = resolveTimeFormat(preference, systemFormat);
  return resolved === "12h" ? { hour12: true } : { hourCycle: "h23" };
}

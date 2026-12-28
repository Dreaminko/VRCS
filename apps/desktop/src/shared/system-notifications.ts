import { invoke, isTauri } from "@tauri-apps/api/core";

import { createExternalStore, useStoreValue, type StoreListener } from "./external-store.ts";
import type { AutomationExecutedEvent } from "./protocol/runtime.ts";

export type SystemNotificationTone = "info" | "success" | "warning" | "error";

export interface SystemNotificationPayload {
  title: string;
  body: string;
  tone?: SystemNotificationTone;
  silent?: boolean;
}

export interface SystemNotificationPreferences {
  enabled: boolean;
  notifyOnAutomationSuccess: boolean;
  silent: boolean;
}

export interface SystemNotificationRuntime {
  isNative: () => boolean;
  sendNative: (payload: Required<SystemNotificationPayload>) => Promise<void>;
  sendBrowser?: (payload: Required<SystemNotificationPayload>) => Promise<boolean>;
}

export interface AutomationNotificationLabels {
  succeededTitle: string;
  executedMessage: string;
  failedMessage: string;
}

export interface PlannedAutomationNotifications {
  inAppToast: {
    message: string;
    undoAvailable: boolean;
  } | null;
  systemNotifications: Array<Required<SystemNotificationPayload>>;
}

const STORAGE_KEY = "vrcs.systemNotifications";

export const DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES: SystemNotificationPreferences = Object.freeze({
  enabled: true,
  notifyOnAutomationSuccess: false,
  silent: false,
});

function normalizePreferences(raw: unknown): SystemNotificationPreferences {
  if (!raw || typeof raw !== "object") {
    return { ...DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES };
  }
  const value = raw as Record<string, unknown>;
  return {
    enabled: typeof value.enabled === "boolean"
      ? value.enabled
      : DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES.enabled,
    notifyOnAutomationSuccess: typeof value.notifyOnAutomationSuccess === "boolean"
      ? value.notifyOnAutomationSuccess
      : DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES.notifyOnAutomationSuccess,
    silent: typeof value.silent === "boolean"
      ? value.silent
      : DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES.silent,
  };
}

function preferencesEqual(
  left: SystemNotificationPreferences,
  right: SystemNotificationPreferences,
): boolean {
  return left.enabled === right.enabled
    && left.notifyOnAutomationSuccess === right.notifyOnAutomationSuccess
    && left.silent === right.silent;
}

export function readSystemNotificationPreferences(): SystemNotificationPreferences {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES };
    return normalizePreferences(JSON.parse(raw));
  } catch {
    return { ...DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES };
  }
}

let storageListening = false;

function handleStorageEvent(event: StorageEvent): void {
  if (event.key !== null && event.key !== STORAGE_KEY) return;
  preferencesStore.publish(readSystemNotificationPreferences());
}

const preferencesStore = createExternalStore<SystemNotificationPreferences>(
  () => (typeof window !== "undefined"
    ? readSystemNotificationPreferences()
    : { ...DEFAULT_SYSTEM_NOTIFICATION_PREFERENCES }),
  {
    isEqual: preferencesEqual,
    onSubscribersChange: (count) => {
      if (typeof window === "undefined") return;
      if (count > 0 && !storageListening) {
        storageListening = true;
        window.addEventListener("storage", handleStorageEvent);
      } else if (count === 0 && storageListening) {
        storageListening = false;
        window.removeEventListener("storage", handleStorageEvent);
      }
    },
  },
);

export function currentSystemNotificationPreferences(): SystemNotificationPreferences {
  return preferencesStore.get();
}

export function updateSystemNotificationPreferences(
  patch: Partial<SystemNotificationPreferences>,
): SystemNotificationPreferences {
  const current = preferencesStore.get();
  const next = normalizePreferences({ ...current, ...patch });
  if (preferencesEqual(current, next)) return current;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Keep the updated preference in memory when storage is unavailable.
  }
  preferencesStore.publish(next);
  return preferencesStore.get();
}

export function subscribeSystemNotificationPreferences(listener: StoreListener): () => void {
  return preferencesStore.subscribe(listener);
}

export function useSystemNotificationPreferences(): SystemNotificationPreferences {
  return useStoreValue(preferencesStore);
}

const defaultRuntime: SystemNotificationRuntime = {
  isNative: isTauri,
  sendNative: async (payload) => {
    await invoke("send_system_notification", {
      request: {
        title: payload.title,
        body: payload.body,
        tone: payload.tone,
        silent: payload.silent,
      },
    });
  },
  sendBrowser: async (payload) => {
    if (typeof window === "undefined" || typeof window.Notification === "undefined") {
      return false;
    }
    let permission = window.Notification.permission;
    if (permission === "default") {
      try {
        permission = await window.Notification.requestPermission();
      } catch {
        return false;
      }
    }
    if (permission !== "granted") return false;
    new window.Notification(payload.title, {
      body: payload.body,
      silent: payload.silent,
    });
    return true;
  },
};

export async function sendSystemNotification(
  payload: SystemNotificationPayload,
  options?: {
    respectPreference?: boolean;
    preferences?: SystemNotificationPreferences;
    runtime?: SystemNotificationRuntime;
  },
): Promise<boolean> {
  const prefs = options?.preferences ?? currentSystemNotificationPreferences();
  const respectPreference = options?.respectPreference ?? true;
  if (respectPreference && !prefs.enabled) {
    return false;
  }

  const title = payload.title.trim();
  const body = payload.body.trim();
  if (!title && !body) return false;

  const normalized: Required<SystemNotificationPayload> = {
    title: title || "VRCS",
    body,
    tone: payload.tone ?? "info",
    silent: payload.silent ?? prefs.silent,
  };

  const adapter = options?.runtime ?? defaultRuntime;
  if (adapter.isNative()) {
    await adapter.sendNative(normalized);
    return true;
  }
  if (adapter.sendBrowser) {
    return adapter.sendBrowser(normalized);
  }
  return false;
}

export function planAutomationNotifications(
  event: AutomationExecutedEvent,
  preferences: SystemNotificationPreferences,
  labels: AutomationNotificationLabels,
): PlannedAutomationNotifications {
  const notifications = Array.isArray(event.notifications) ? event.notifications : [];
  const inAppItems = notifications.filter(
    (item) => (item.channel ?? "in_app") !== "system" && item.message.trim().length > 0,
  );
  const systemItems = notifications.filter(
    (item) => item.channel === "system" || item.channel === "both",
  );

  let inAppToast: PlannedAutomationNotifications["inAppToast"] = null;
  if (inAppItems.length > 0) {
    inAppToast = {
      message: inAppItems[0].message.trim(),
      undoAvailable: event.undo_available,
    };
  } else if (event.status === "failed") {
    inAppToast = {
      message: labels.failedMessage,
      undoAvailable: event.undo_available,
    };
  } else if (event.mutated_runtime !== false && systemItems.length === 0) {
    inAppToast = {
      message: labels.executedMessage,
      undoAvailable: event.undo_available,
    };
  } else if (event.mutated_runtime === true) {
    inAppToast = {
      message: labels.executedMessage,
      undoAvailable: event.undo_available,
    };
  }

  const systemNotifications: Array<Required<SystemNotificationPayload>> = [];
  if (preferences.enabled) {
    for (const item of systemItems) {
      const customTitle = item.title?.trim() ?? "";
      const customMessage = item.message.trim();
      if (!customTitle && !customMessage) continue;
      systemNotifications.push({
        title: customTitle || event.automation_name || "VRCS",
        body: customMessage || labels.executedMessage,
        tone: item.tone ?? "info",
        silent: preferences.silent,
      });
    }

    const wantsSuccessNotify = Boolean(
      preferences.notifyOnAutomationSuccess || event.notify_on_success,
    );
    const didExecuteSuccessfully =
      event.status === "succeeded"
      && (event.executed_any ?? (event.mutated_runtime !== false));

    if (wantsSuccessNotify && didExecuteSuccessfully && systemNotifications.length === 0) {
      systemNotifications.push({
        title: labels.succeededTitle,
        body: labels.executedMessage,
        tone: "success",
        silent: preferences.silent,
      });
    }
  }

  return {
    inAppToast,
    systemNotifications,
  };
}

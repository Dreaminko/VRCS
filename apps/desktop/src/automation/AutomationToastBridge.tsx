import { useEffect, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import { subscribeCoreAutomationExecuted } from "../core-client/useCoreEventStream";
import {
  currentSystemNotificationPreferences,
  planAutomationNotifications,
  sendSystemNotification,
  subscribeSystemNotificationPreferences,
} from "../shared/system-notifications";
import { useUndoToast } from "../shared/ui/UndoToast";
import { automationApi } from "./api";

export function AutomationToastBridge({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation();
  const { showUndoToast } = useUndoToast();
  const notificationPrefs = useSyncExternalStore(
    subscribeSystemNotificationPreferences,
    currentSystemNotificationPreferences,
  );

  useEffect(() => {
    if (!enabled) return;
    return subscribeCoreAutomationExecuted((event) => {
      const plan = planAutomationNotifications(event, notificationPrefs, {
        succeededTitle: t("automation.systemNotify.succeededTitle"),
        executedMessage: t("automation.toast.executed", { name: event.automation_name }),
        failedMessage: t("automation.toast.failed", { name: event.automation_name }),
      });

      if (plan.inAppToast) {
        showUndoToast({
          message: plan.inAppToast.message,
          undoLabel: plan.inAppToast.undoAvailable ? t("automation.actions.undo") : t("common.close"),
          onUndo: plan.inAppToast.undoAvailable
            ? async () => {
                await automationApi.undo();
              }
            : () => {},
        });
      }

      for (const item of plan.systemNotifications) {
        void sendSystemNotification(item, {
          respectPreference: true,
          preferences: notificationPrefs,
        }).catch((error) => {
          console.warn("Failed to deliver system notification", error);
        });
      }
    });
  }, [enabled, notificationPrefs, showUndoToast, t]);

  return null;
}

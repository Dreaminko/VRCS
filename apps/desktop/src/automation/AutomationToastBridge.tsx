import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { subscribeCoreAutomationExecuted } from "../core-client/useCoreEventStream";
import { useUndoToast } from "../shared/ui/UndoToast";
import { automationApi } from "./api";

export function AutomationToastBridge({ enabled }: { enabled: boolean }) {
  const { t } = useTranslation();
  const { showUndoToast } = useUndoToast();

  useEffect(() => {
    if (!enabled) return;
    return subscribeCoreAutomationExecuted((event) => {
      const customMessage = event.notifications[0]?.message;
      const message = customMessage
        || (event.status === "failed"
          ? t("automation.toast.failed", { name: event.automation_name })
          : t("automation.toast.executed", { name: event.automation_name }));
      showUndoToast({
        message,
        undoLabel: event.undo_available ? t("automation.actions.undo") : t("common.close"),
        onUndo: event.undo_available
          ? async () => {
              await automationApi.undo();
            }
          : () => {},
      });
    });
  }, [enabled, showUndoToast, t]);

  return null;
}

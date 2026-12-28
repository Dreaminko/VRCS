import { Bell } from "lucide-react";
import { useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import {
  currentSystemNotificationPreferences,
  sendSystemNotification,
  subscribeSystemNotificationPreferences,
  updateSystemNotificationPreferences,
} from "../../shared/system-notifications";
import { PreferenceToggle } from "../SettingsControls";

export function NotificationSettingsCard({
  automationEnabled = true,
}: {
  automationEnabled?: boolean;
}) {
  const { t } = useTranslation();
  const prefs = useSyncExternalStore(
    subscribeSystemNotificationPreferences,
    currentSystemNotificationPreferences,
  );
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<{ kind: "sent" | "failed"; detail?: string } | null>(null);

  const handleSendTest = async () => {
    if (testing || !prefs.enabled) return;
    setTesting(true);
    setTestResult(null);
    try {
      const delivered = await sendSystemNotification(
        {
          title: t("settings.notifications.testTitle"),
          body: t("settings.notifications.testBody"),
          tone: "info",
          silent: prefs.silent,
        },
        { respectPreference: true, preferences: prefs },
      );
      setTestResult(delivered ? { kind: "sent" } : { kind: "failed" });
    } catch (error) {
      setTestResult({
        kind: "failed",
        detail: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setTesting(false);
    }
  };

  return (
    <section className="system-settings-group" aria-labelledby="system-notifications-title">
      <div className="section-heading">
        <div>
          <Bell size={18} />
          <h3 id="system-notifications-title">{t("settings.notifications.title")}</h3>
        </div>
      </div>
      <div className="settings-toggle-list settings-toggle-grid">
        <PreferenceToggle
          title={t("settings.notifications.enable")}
          className={automationEnabled ? "settings-toggle-span" : undefined}
          checked={prefs.enabled}
          disabled={false}
          onChange={(enabled) => {
            setTestResult(null);
            updateSystemNotificationPreferences({ enabled });
          }}
        />
        {automationEnabled && (
          <PreferenceToggle
            title={t("settings.notifications.automationSuccess")}
            checked={prefs.notifyOnAutomationSuccess}
            disabled={!prefs.enabled}
            onChange={(notifyOnAutomationSuccess) =>
              updateSystemNotificationPreferences({ notifyOnAutomationSuccess })
            }
          />
        )}
        <PreferenceToggle
          title={t("settings.notifications.silent")}
          checked={prefs.silent}
          disabled={!prefs.enabled}
          onChange={(silent) => updateSystemNotificationPreferences({ silent })}
        />
      </div>
      <div className="system-onboarding-setting">
        <div>
          <strong>{t("settings.notifications.test")}</strong>
          {testResult && (
            <p
              className={testResult.kind === "failed" ? "settings-validation-error" : "settings-inline-message"}
              role={testResult.kind === "failed" ? "alert" : "status"}
            >
              {testResult.kind === "sent"
                ? t("settings.notifications.testSent")
                : testResult.detail
                  ? t("settings.notifications.testFailedDetail", { detail: testResult.detail })
                  : t("settings.notifications.testFailed")}
            </p>
          )}
        </div>
        <button
          className="secondary-button"
          type="button"
          disabled={!prefs.enabled || testing}
          onClick={() => void handleSendTest()}
        >
          {t(testing ? "settings.notifications.testing" : "settings.notifications.testAction")}
        </button>
      </div>
    </section>
  );
}

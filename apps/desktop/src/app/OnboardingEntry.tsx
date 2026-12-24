import { lazy, Suspense } from "react";
import { useTranslation } from "react-i18next";

import { useHealth } from "../core-client/health-store";
import { SectionErrorBoundary } from "../shared/ui/AppErrorBoundary";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { ErrorBanner } from "./components/ErrorBanner";
import { WindowChrome } from "../shell/WindowChrome";
import type { AppWorkspace } from "./useAppWorkspace";
import "../styles/onboarding.css";

const OnboardingWizard = lazy(() => import("../onboarding/OnboardingWizard").then(
  ({ OnboardingWizard }) => ({ default: OnboardingWizard }),
));

export function OnboardingEntry({
  onboarding,
  runtime,
  capture,
  settings,
}: {
  onboarding: AppWorkspace["onboarding"];
  runtime: AppWorkspace["runtime"];
  capture: AppWorkspace["capture"];
  settings: AppWorkspace["settings"];
}) {
  const { t } = useTranslation();
  const liveHealth = useHealth();

  const hasLoadError = runtime.startupFailed || Boolean(runtime.error);
  const loadMessage = runtime.startupFailed
    ? t("errors.core.initialize")
    : (runtime.error ?? t("common.loading"));

  return (
    <div className="app-shell onboarding-shell">
      <WindowChrome />
      {onboarding.status === "loading" || !settings.value ? (
        <div className="onboarding-loading" role={hasLoadError ? "alert" : "status"} data-tauri-drag-region>
          <span className="onboarding-loading-mark" data-tauri-drag-region>VRCS</span>
          {hasLoadError ? (
            <InlineAlert tone="error" compact className="onboarding-message error">
              {loadMessage}
            </InlineAlert>
          ) : (
            <p data-tauri-drag-region>{loadMessage}</p>
          )}
          {hasLoadError && (
            <button
              className="primary-button"
              type="button"
              onClick={() => void (runtime.startupFailed ? runtime.retry() : settings.refresh())}
            >
              {t("common.retry")}
            </button>
          )}
        </div>
      ) : (
        <>
          {runtime.error && (
            <div className="onboarding-error-banner">
              <ErrorBanner
                error={runtime.error}
                retryable={runtime.startupFailed}
                onRetry={() => void runtime.retry()}
                onSuppressForSession={runtime.suppressErrorForSession}
                onClose={runtime.dismissError}
              />
            </div>
          )}
          <SectionErrorBoundary section="onboarding">
            <Suspense
              fallback={(
                <div className="onboarding-loading" role="status" data-tauri-drag-region>
                  <span className="onboarding-loading-mark" data-tauri-drag-region>VRCS</span>
                  <p data-tauri-drag-region>{t("common.loading")}</p>
                </div>
              )}
            >
              <OnboardingWizard
                initialStep={onboarding.step}
                settings={settings.value}
                health={liveHealth ?? runtime.health}
                devices={settings.devices.items}
                devicesReady={settings.devices.ready}
                devicesError={settings.devices.error}
                onRefreshDevices={settings.devices.refresh}
                onRefreshSettings={settings.refresh}
                onModelsChanged={settings.asr.refresh}
                onStartMicrophoneTest={capture.startMicrophoneTest}
                onStopMicrophoneTest={capture.stopMicrophoneTest}
                onSave={settings.save}
                onUpdateSettings={settings.update}
                onProgress={onboarding.saveProgress}
                onSkip={onboarding.skip}
                onComplete={onboarding.finish}
              />
            </Suspense>
          </SectionErrorBoundary>
        </>
      )}
    </div>
  );
}

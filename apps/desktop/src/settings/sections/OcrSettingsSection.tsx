import { useEffect, useEffectEvent, useState } from "react";
import { Gamepad2, HardDrive, ScanEye } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { VrOcrStatus } from "../../integrations/types";
import type { ApiProfileView } from "../../providers/types";
import type { Settings } from "../types";
import type { ApplySettings } from "../settings-types";
import { getVrOverlayStatus, listenVrOverlayStatus, openVrOcrBindings } from "../../integrations/vr-overlay-native";
import { getDesktopOcrStatus, listenDesktopOcrStatus } from "../../ocr/api";
import { applyDesktopOcrStatus, type DesktopOcrStatus } from "../../ocr/status";
import { localizedError } from "../../shared/app-utils";
import { patchOcr } from "../vr-overlay-settings";
import { OcrSettingsCard } from "./OcrSettingsCard";
import { VisionSettingsCard } from "./VisionSettingsCard";
import { patchVision } from "../vision-settings";
import { PreferenceToggle } from "../SettingsControls";
import { CapabilityNotice, CapabilitySection, usePlatformCapabilities } from "../../core-client/capabilities";
import { InlineAlert } from "../../shared/ui/InlineAlert";

export function OcrSettingsSection({ vrAvailable, draft, profiles, applySettings, onManageLocalModels, onOpenModelAssignments }: {
  vrAvailable: boolean;
  draft: Settings;
  profiles: ApiProfileView[];
  applySettings: ApplySettings;
  onManageLocalModels?: () => void;
  onOpenModelAssignments?: () => void;
}) {
  const { t } = useTranslation();
  const { desktop } = usePlatformCapabilities();
  const [runtime, setRuntime] = useState<VrOcrStatus>();
  const [desktopStatus, setDesktopStatus] = useState<DesktopOcrStatus | null>(null);
  const [statusError, setStatusError] = useState("");
  const [statusRetryToken, setStatusRetryToken] = useState(0);
  const [bindingError, setBindingError] = useState("");
  const onStatusFailed = useEffectEvent((reason: unknown) => {
    setStatusError(localizedError(reason, t, "settings.vrOcr.statusFailed"));
  });
  const showVrSceneCaptureNotice = draft.features.vr_overlay && Boolean(desktop && !desktop.vr.scene_capture.supported);
  const vrInputEnabled = draft.features.vr_overlay && (
    (draft.features.ocr && draft.ocr.master_enabled && draft.ocr.enabled)
    || (draft.features.visual_question_answering && draft.vision.enabled && draft.vision.vr_enabled)
  );
  useEffect(() => {
    if (!draft.features.ocr) {
      setStatusError("");
      return;
    }
    let disposed = false;
    const stops: Array<() => void> = [];
    setStatusError("");
    const subscribe = async () => {
      if (vrAvailable) {
        const vrStop = await listenVrOverlayStatus((next) => { if (!disposed) setRuntime(next.ocr); });
        if (disposed) { vrStop(); return; }
        stops.push(vrStop);
      }
      const desktopStop = await listenDesktopOcrStatus((next) => {
        if (!disposed) setDesktopStatus((current) => applyDesktopOcrStatus(current, next));
      });
      if (disposed) { desktopStop(); return; }
      stops.push(desktopStop);
      const [vr, desktop] = await Promise.all([vrAvailable ? getVrOverlayStatus() : undefined, getDesktopOcrStatus()]);
      if (!disposed) {
        setStatusError("");
        setRuntime(vr?.ocr);
        setDesktopStatus((current) => applyDesktopOcrStatus(current, desktop));
      }
    };
    void subscribe().catch((reason) => {
      if (!disposed) {
        onStatusFailed(reason);
      }
    });
    return () => { disposed = true; stops.forEach((stop) => stop()); };
  }, [vrAvailable, draft.features.ocr, statusRetryToken]);
  return <div className="settings-section settings-section-active vr-overlay-section ocr-settings-section"
    id="settings-panel-vision" role="tabpanel" aria-labelledby="settings-tab-vision">
    <div className="section-heading">
      <div><ScanEye size={18} /><h2>{t("settings.categories.vision")}</h2></div>
      {onManageLocalModels && <button className="secondary-button" type="button" onClick={onManageLocalModels}>
        <HardDrive size={15} />{t("settings.modelAssignments.manageLocalModels")}
      </button>}
    </div>
    <CapabilitySection capability={desktop?.screenshot}>
      {showVrSceneCaptureNotice && (
        <CapabilityNotice capability={desktop?.vr.scene_capture} />
      )}
      {draft.features.ocr && statusError && (
        <InlineAlert
          tone="error"
          compact
          className="vr-overlay-native-error"
          actionLabel={t("common.retry")}
          onAction={() => setStatusRetryToken((count) => count + 1)}
        >
          {statusError}
        </InlineAlert>
      )}
      {vrAvailable && <section className="vr-overlay-card" aria-label={t("settings.vrOcr.gesture")}>
        <PreferenceToggle title={t("settings.vrOcr.gesture")} checked={draft.ocr.hand_gesture_enabled}
          description={t("settings.vrOcr.gestureDescription")}
          disabled={false} onChange={(hand_gesture_enabled) => applySettings((current) => patchOcr(current, { hand_gesture_enabled }))} />
        <div className="vr-overlay-card-actions">
          <button className="secondary-button" type="button" disabled={!vrInputEnabled}
            onClick={() => { setBindingError(""); void openVrOcrBindings().catch(() => setBindingError(t("settings.vrOcr.bindingFailed"))); }}>
            <Gamepad2 size={15} />{t("settings.vrOcr.bindings")}
          </button>
        </div>
        {bindingError && (
          <InlineAlert tone="error" compact className="vr-overlay-native-error">
            {bindingError}
          </InlineAlert>
        )}
      </section>}
      {draft.features.ocr && <div id="vision-ocr"><OcrSettingsCard vrAvailable={vrAvailable} config={draft.ocr} profiles={profiles} disabled={false}
        defaultModel={draft.model_defaults.translation}
        defaultVisionModel={draft.model_defaults.vision}
        globalGpuPreference={draft.local_inference?.gpu_preference}
        runtime={runtime} desktopStatus={desktopStatus}
        onManageLocalModels={onManageLocalModels}
        onOpenModelAssignments={onOpenModelAssignments}
        onChange={(patch) => applySettings((current) => patchOcr(current, patch))} /></div>}
      {draft.features.visual_question_answering && <VisionSettingsCard config={draft.vision}
        vrAvailable={vrAvailable} disabled={false}
        hideVrSceneCaptureNotice={showVrSceneCaptureNotice}
        onChange={(patch) => applySettings((current) => patchVision(current, patch))} />}
    </CapabilitySection>
  </div>;
}

import { useState } from "react";
import { ChevronDown, Eye, Monitor, RectangleGoggles } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { VrOcrWristSettings } from "../../integrations/types";
import { TRANSLATION_LANGUAGE_CODES } from "../../translation/translation-languages";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { ShortcutField } from "../../shared/ui/ShortcutField";
import type { VisionDisplayMode, VisionSettings } from "../types";
import { PreferenceToggle, RangeField, Select } from "../SettingsControls";
import { DEFAULT_OCR_WRIST_SETTINGS } from "../vr-overlay-settings";
import { VISION_LIMITS } from "../vision-settings";
import { openDesktopVision } from "../../vision/api";
import { useDesktopVisionSession } from "../../vision/useDesktopVisionSession";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { usePlatformCapabilities } from "../../core-client/capabilities";
import { InlineAlert } from "../../shared/ui/InlineAlert";

export function VisionSettingsCard({ config, vrAvailable, disabled, hideVrSceneCaptureNotice = false, onChange }: {
  config: VisionSettings;
  vrAvailable: boolean;
  disabled: boolean;
  hideVrSceneCaptureNotice?: boolean;
  onChange: (patch: Partial<VisionSettings>) => void;
}) {
  const { t } = useTranslation();
  const { desktop } = usePlatformCapabilities();
  const { status: desktopStatus, statusError } = useDesktopVisionSession();

  const [openError, setOpenError] = useState(false);

  const wrist = config.wrist ?? DEFAULT_OCR_WRIST_SETTINGS;
  const updateWrist = (patch: Partial<VrOcrWristSettings>) => onChange({ wrist: { ...wrist, ...patch } });
  return <section className="vr-overlay-card vision-settings-card" id="vision-question-answering" aria-labelledby="vision-heading">
    <header className="vr-overlay-card-heading vr-overlay-feature-heading">
      <div><Eye size={18} /><span>
        <strong id="vision-heading">{t("settings.vision.title")}</strong>
        <small>{t("settings.vision.description")}</small>
      </span></div>
      <PreferenceToggle title={t("settings.vision.enable")} hideLabel checked={config.enabled}
        disabled={disabled} onChange={(enabled) => onChange({ enabled })} />
    </header>
    <SettingsDisclosure open={config.enabled}>
      <div className="system-select-setting">
        <div><strong>{t("settings.vision.answerLanguage")}</strong></div>
        <LanguagePicker
          label={t("settings.vision.answerLanguage")}
          hideLabel
          value={config.answer_language}
          languageCodes={TRANSLATION_LANGUAGE_CODES}
          disabled={disabled}
          onChange={(answer_language) => onChange({ answer_language })}
        />
      </div>
      <details className="vision-settings-details">
        <summary><span>{t("settings.vision.systemPrompt")}</span><ChevronDown size={16} /></summary>
        <label className="field translation-prompt-field">
          <textarea key={config.system_prompt} aria-label={t("settings.vision.systemPrompt")}
            defaultValue={config.system_prompt} rows={4} maxLength={20000} disabled={disabled}
            onBlur={(event) => { const system_prompt = event.target.value; if (system_prompt.trim() && system_prompt !== config.system_prompt) onChange({ system_prompt }); else event.target.value = config.system_prompt; }} />
        </label>
      </details>
      <details className="vision-settings-details">
        <summary><span>{t("settings.vision.limits")}</span><ChevronDown size={16} /></summary>
        <div className="vr-overlay-range-grid">
          {Object.entries(VISION_LIMITS).filter(([field]) => field !== "display_seconds").map(([field, range]) => <RangeField key={field}
            label={t(`settings.vision.${field}`)} value={config[field as keyof typeof VISION_LIMITS]} {...range}
            disabled={disabled} formatValue={(value) => field === "max_output_tokens" && value === 0 ? t("settings.vision.unlimited")
              : field === "asr_finalize_timeout_ms" ? `${value} ms` : field.endsWith("seconds") ? `${value} s` : String(value)}
            onCommit={(value) => onChange({ [field]: value })} />)}
        </div>
      </details>
      <section className="vision-settings-group" aria-labelledby="vision-desktop-heading">
        <header className="vr-overlay-card-heading vr-overlay-feature-heading">
          <div><Monitor size={18} /><span><strong id="vision-desktop-heading">{t("settings.vision.desktopTitle")}</strong></span></div>
          <PreferenceToggle title={t("settings.vision.desktopEnable")} hideLabel checked={config.desktop_enabled}
            disabled={disabled || !config.enabled} onChange={(desktop_enabled) => onChange({ desktop_enabled })} />
        </header>
        <SettingsDisclosure open={config.desktop_enabled}>
          <p className="vision-settings-note">{t("settings.vision.desktopDescription")}</p>
          <ShortcutField label={t("settings.vision.desktopShortcut")} value={config.desktop_shortcut} disabled={disabled}

            onChange={(desktop_shortcut) => onChange({ desktop_shortcut })} />

          {desktopStatus?.shortcut_error && (
            <InlineAlert
              tone="error"
              compact
              tooltip={desktopStatus.shortcut_error}
              className="vr-overlay-native-error"
            >
              {t(`visionWindow.errors.${desktopStatus.shortcut_error.replace("desktop_vision.", "")}`, { defaultValue: t("visionWindow.errors.shortcutFailed") })}
            </InlineAlert>
          )}
          {config.enabled && config.desktop_enabled && desktopStatus?.available === false && (
            <InlineAlert tone="error" compact className="vr-overlay-native-error">
              {t("visionWindow.errors.unavailable")}
            </InlineAlert>
          )}
          {(statusError || openError) && (
            <InlineAlert tone="error" compact className="vr-overlay-native-error">
              {t(statusError ? "visionWindow.errors.statusFailed" : "visionWindow.errors.openFailed")}
            </InlineAlert>
          )}
          <div className="vr-overlay-card-actions">
            <button className="secondary-button" type="button" disabled={disabled || !config.enabled || !config.desktop_enabled}
              onClick={() => { setOpenError(false); void openDesktopVision().catch(() => setOpenError(true)); }}>
              <Eye size={15} />{t("settings.vision.openDesktop")}
            </button>
          </div>
        </SettingsDisclosure>
      </section>
      <section className="vision-settings-group" aria-labelledby="vision-wrist-heading">
        <header className="vr-overlay-card-heading vr-overlay-feature-heading">
          <div><RectangleGoggles size={18} /><span>
            <strong id="vision-wrist-heading">{t("settings.vision.wristTitle")}</strong>
            {!vrAvailable && !(hideVrSceneCaptureNotice && desktop && !desktop.vr.scene_capture.supported) && (
              <small>
                {desktop && !desktop.vr.scene_capture.supported
                  ? t("platform.vr.scene_capture_unavailable")
                  : t("settings.vision.vrUnavailable")}
              </small>
            )}
          </span></div>
          <PreferenceToggle title={t("settings.vision.vrEnable")} hideLabel checked={config.vr_enabled}
            disabled={disabled || !config.enabled || !vrAvailable} onChange={(vr_enabled) => onChange({ vr_enabled })} />
        </header>
        <SettingsDisclosure open={config.vr_enabled}>
          <Select label={t("settings.vision.displayMode")} value={config.display_mode ?? "world"}
            options={[
              { value: "world", label: t("settings.vision.displayModes.world") },
              { value: "wrist", label: t("settings.vision.displayModes.wrist") },
            ]}
            disabled={disabled || !vrAvailable} onChange={(display_mode) => onChange({ display_mode: display_mode as VisionDisplayMode })} />
          <RangeField label={t("settings.vision.display_seconds")} value={config.display_seconds}
            {...VISION_LIMITS.display_seconds} disabled={disabled || !vrAvailable} formatValue={(value) => `${value}s`}
            onCommit={(display_seconds) => onChange({ display_seconds })} />
          <div className="vr-overlay-field-grid">
            <RangeField label={t("settings.vrOverlay.fontSize")} value={wrist.font_size_px} min={18} max={72} step={1}
              disabled={disabled} formatValue={(value) => `${value}px`} onCommit={(font_size_px) => updateWrist({ font_size_px })} />
            <RangeField label={t("settings.vrOverlay.opacity")} value={wrist.opacity} min={0.1} max={1} step={0.05}
              disabled={disabled} formatValue={(value) => `${Math.round(value * 100)}%`} onCommit={(opacity) => updateWrist({ opacity })} />
          </div>
        </SettingsDisclosure>
      </section>
    </SettingsDisclosure>
  </section>;
}

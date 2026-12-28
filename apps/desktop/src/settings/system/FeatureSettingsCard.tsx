import {
  Blocks,
  BookOpenText,
  Eye,
  GraduationCap,
  Layers3,
  MonitorSmartphone,
  Plug,
  Plus,
  PlusCircle,
  RadioTower,
  ScanText,
  Server,
  Webhook,
  Workflow,
  X,
} from "lucide-react";
import { useMemo, useState, type ComponentType } from "react";
import { useTranslation } from "react-i18next";

import { usePlatformCapabilities } from "../../core-client/capabilities";
import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { OscInboundIcon } from "../../shared/ui/OscInboundIcon";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import { UniTextIcon } from "../../shared/ui/UniTextIcon";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import {
  applyFeaturePreset,
  areFeatureSettingsEqual,
  FEATURE_KEYS,
  FEATURE_PRESET_MODES,
  matchFeaturePreset,
  type FeaturePresetMode,
} from "../feature-presets";
import type { FeatureKey, FeatureSettings } from "../types";

type FeatureIconComponent = ComponentType<{
  size?: number | string;
  className?: string;
  "aria-hidden"?: boolean | "true" | "false";
}>;

const FEATURE_ICONS: Record<FeatureKey, FeatureIconComponent> = {
  glossary: BookOpenText,
  learning: GraduationCap,
  automation: Workflow,
  anki: PlusCircle,
  ocr: ScanText,
  visual_question_answering: Eye,
  vr_overlay: Layers3,
  osc_inbound: OscInboundIcon,
  unitext: UniTextIcon,
  external_api: Webhook,
  mcp: Plug,
  lan_server: Server,
  lan_display: MonitorSmartphone,
  vrcx: RadioTower,
};

export function FeatureSettingsCard({
  features,
  disabled,
  onUpdate,
}: {
  features: FeatureSettings;
  disabled: boolean;
  onUpdate: (
    update: (current: FeatureSettings) => FeatureSettings,
    afterError?: () => void,
  ) => void;
}) {
  const { t } = useTranslation();
  const { desktop } = usePlatformCapabilities();
  const [manualCustom, setManualCustom] = useState(false);
  const matchedPreset = matchFeaturePreset(features);
  const activeMode: FeaturePresetMode =
    matchedPreset === null || manualCustom ? "custom" : matchedPreset;
  const customOpen = activeMode === "custom";

  const enabledKeys = useMemo(
    () => FEATURE_KEYS.filter((key) => features[key]),
    [features],
  );
  const hiddenKeys = useMemo(
    () => FEATURE_KEYS.filter((key) => !features[key]),
    [features],
  );

  const enabledList = useAnimatedList(enabledKeys, customOpen);
  const hiddenList = useAnimatedList(hiddenKeys, customOpen);

  const vrOverlayUnsupported = !desktop?.vr.subtitles.supported;
  const vrOverlayReason = vrOverlayUnsupported && desktop?.vr.subtitles.reason_code
    ? t(`platform.${desktop.vr.subtitles.reason_code.replace(/^platform\./, "")}`)
    : undefined;

  const selectMode = (mode: FeaturePresetMode) => {
    if (disabled) return;
    enabledList.clearPendingRemovals();
    hiddenList.clearPendingRemovals();
    if (mode === "custom") {
      setManualCustom(true);
      return;
    }
    const previousManualCustom = manualCustom;
    const nextPreview = applyFeaturePreset(features, mode);
    setManualCustom(false);
    if (areFeatureSettingsEqual(features, nextPreview)) return;
    onUpdate(
      (current) => applyFeaturePreset(current, mode),
      () => setManualCustom(previousManualCustom),
    );
  };

  const toggleFeature = (key: FeatureKey, enabled: boolean) => {
    setManualCustom(true);
    onUpdate((current) => ({ ...current, [key]: enabled }));
  };

  const renderChip = (key: FeatureKey, enabled: boolean) => {
    const list = enabled ? enabledList : hiddenList;
    const removing = list.isRemoving(key);
    const unavailable = key === "vr_overlay" && vrOverlayUnsupported;
    const chipDisabled = disabled || unavailable || removing;
    const title = t(`settings.features.${key}`);
    const tooltip = unavailable ? vrOverlayReason : undefined;
    const Icon = FEATURE_ICONS[key];

    return (
      <button
        key={key}
        ref={list.bindItemRef(key)}
        type="button"
        role="switch"
        aria-checked={enabled}
        aria-label={title}
        aria-description={tooltip}
        data-feature-key={key}
        data-tooltip={tooltip}
        disabled={chipDisabled}
        className={`language-chip system-feature-chip ${enabled ? "is-enabled" : "is-hidden"}${removing ? " is-removing" : ""}`}
        onClick={() => list.scheduleRemove(key, () => toggleFeature(key, !enabled))}
      >
        <Icon className="system-feature-chip-icon" size={14} aria-hidden="true" />
        <span>{title}</span>
        {enabled
          ? <X className="system-feature-chip-action" size={13} aria-hidden="true" />
          : <Plus className="system-feature-chip-action" size={13} aria-hidden="true" />}
      </button>
    );
  };

  return (
    <section className="system-settings-group system-features-group" aria-labelledby="system-features-title">
      <div className="section-heading">
        <div><Blocks size={18} /><h3 id="system-features-title">{t("settings.features.title")}</h3></div>
      </div>
      <div className="system-features-mode-setting">
        <div>
          <strong>{t("settings.features.mode")}</strong>
        </div>
        <SegmentedToggleGroup className="system-features-mode-group" aria-label={t("settings.features.mode")}>
          {FEATURE_PRESET_MODES.map((mode) => (
            <button
              key={mode}
              type="button"
              disabled={disabled}
              aria-pressed={activeMode === mode}
              className={activeMode === mode ? "active" : ""}
              onClick={() => selectMode(mode)}
            >
              {t(`settings.features.modes.${mode}`)}
            </button>
          ))}
        </SegmentedToggleGroup>
      </div>
      <SettingsDisclosure open={customOpen}>
        <div className="system-features-buckets">
          <fieldset
            className="system-features-bucket system-features-bucket-enabled"
            ref={enabledList.bindContainerRef}
          >
            <legend>
              <span>{t("settings.features.enabledGroup")}</span>
              <span className="system-features-bucket-count" aria-hidden="true">{enabledKeys.length}</span>
            </legend>
            <div className="system-features-chip-list">
              {enabledKeys.map((key) => renderChip(key, true))}
              {!enabledKeys.length && <small>{t("settings.features.noEnabled")}</small>}
            </div>
          </fieldset>

          <fieldset
            className="system-features-bucket system-features-bucket-hidden"
            ref={hiddenList.bindContainerRef}
          >
            <legend>
              <span>{t("settings.features.hiddenGroup")}</span>
              <span className="system-features-bucket-count" aria-hidden="true">{hiddenKeys.length}</span>
            </legend>
            <div className="system-features-chip-list">
              {hiddenKeys.map((key) => renderChip(key, false))}
              {!hiddenKeys.length && <small>{t("settings.features.noHidden")}</small>}
            </div>
          </fieldset>

          {vrOverlayReason && (
            <p className="system-features-unavailable-note">{vrOverlayReason}</p>
          )}
        </div>
      </SettingsDisclosure>
    </section>
  );
}

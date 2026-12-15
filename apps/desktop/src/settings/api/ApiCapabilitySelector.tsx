import { AudioLines, Languages, Sparkles, Image, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";

import type { ApiCapability } from "../../providers/types";

export const API_CAPABILITY_ICONS: Record<ApiCapability, LucideIcon> = {
  speech_to_text: AudioLines,
  text_generation: Sparkles,
  text_translation: Languages,
  image_understanding: Image,
};

const CAPABILITY_OPTIONS: ReadonlyArray<{
  id: ApiCapability;
  icon: LucideIcon;
}> = [
  { id: "speech_to_text", icon: API_CAPABILITY_ICONS.speech_to_text },
  { id: "text_generation", icon: API_CAPABILITY_ICONS.text_generation },
  { id: "text_translation", icon: API_CAPABILITY_ICONS.text_translation },
  { id: "image_understanding", icon: API_CAPABILITY_ICONS.image_understanding },
];

export type ApiCapabilityTests = Partial<Record<ApiCapability, ReactNode>>;

export function ApiCapabilitySelector({
  available,
  enabled,
  disabled,
  requiredCapability,
  disabledCapabilities,
  descriptions,
  legend,
  description,
  onToggle,
  tests,
  children,
}: {
  available: ApiCapability[];
  enabled: ApiCapability[];
  disabled: boolean;
  requiredCapability?: ApiCapability;
  disabledCapabilities?: ApiCapability[];
  descriptions?: Partial<Record<ApiCapability, string>>;
  legend?: string;
  description?: string;
  onToggle: (capability: ApiCapability) => void;
  tests?: ApiCapabilityTests;
  children?: ReactNode;
}) {
  const { t } = useTranslation();
  const options = CAPABILITY_OPTIONS.filter(({ id }) => available.includes(id));

  return (
    <fieldset className="api-profile-capabilities">
      <legend>{legend ?? t("settings.apiManagement.capabilities.label")}</legend>
      <p>{description ?? t("settings.apiManagement.capabilities.description")}</p>
      <div className="api-profile-capability-list">
        {options.map(({ id, icon: Icon }) => {
          const checked = enabled.includes(id);
          const required = id === requiredCapability;
          const capDisabled = Boolean(disabledCapabilities?.includes(id));
          const controlDisabled = disabled || required || capDisabled;
          const label = t(`settings.apiManagement.capabilities.${id}`);

          return (
            <div className={`api-profile-capability-row${required ? " required" : ""}${capDisabled ? " is-disabled" : ""}`} key={id}>
              <span className="api-profile-capability-icon" aria-hidden="true">
                <Icon size={17} />
              </span>
              <span className="api-profile-capability-copy">
                <span>
                  <strong>{label}</strong>
                  {required && <small className="api-profile-capability-required">{t("settings.apiManagement.capabilities.required")}</small>}
                </span>
                <small>{descriptions?.[id] ?? t(`settings.apiManagement.capabilities.${id}_description`)}</small>
              </span>
              <div className="api-profile-capability-actions">
                {tests?.[id]}
                <button
                  className="settings-switch-button api-profile-capability-switch"
                  type="button"
                  role="switch"
                  aria-checked={checked}
                  aria-label={label}
                  disabled={controlDisabled}
                  onClick={() => onToggle(id)}
                >
                  <span className="switch-track" aria-hidden="true"><span /></span>
                </button>
              </div>
            </div>
          );
        })}
      </div>
      {children}
    </fieldset>
  );
}

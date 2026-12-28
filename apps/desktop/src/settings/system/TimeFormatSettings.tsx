import { useTranslation } from "react-i18next";

import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import { useTimeFormat } from "../../shared/useTimeFormat";

/** Time format preference selector in system settings. */
export function TimeFormatSettings({
  disabled = false,
}: {
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const { timeFormatPreference, setTimeFormatPreference } = useTimeFormat();

  return (
    <div className="system-time-format-setting">
      <div>
        <strong>{t("settings.system.timeFormat")}</strong>
      </div>
      <SegmentedToggleGroup variant="time-format" aria-label={t("settings.system.timeFormat")}>
        {([
          ["system", t("settings.system.followSystem")],
          ["12h", t("settings.system.timeFormat12h")],
          ["24h", t("settings.system.timeFormat24h")],
        ] as const).map(([value, label]) => (
          <button
            key={value}
            type="button"
            aria-pressed={timeFormatPreference === value}
            className={timeFormatPreference === value ? "active" : ""}
            disabled={disabled}
            onClick={() => setTimeFormatPreference(value)}
          >
            {label}
          </button>
        ))}
      </SegmentedToggleGroup>
    </div>
  );
}

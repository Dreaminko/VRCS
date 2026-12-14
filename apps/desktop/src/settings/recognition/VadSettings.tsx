import { Clock3 } from "lucide-react";
import { useTranslation } from "react-i18next";

import {
  recognitionSegmentation,
  recognitionSilenceMinimum,
} from "../../providers/recognition-services";
import type { ProviderServiceDefinition } from "../../providers/types";
import type { Settings } from "../types";
import { PreferenceToggle, RangeField } from "../SettingsControls";

export function VadSettings({
  vad,
  backend,
  service,
  disabled,
  onUpdate,
}: {
  vad: Settings["vad"];
  backend: string;
  service?: ProviderServiceDefinition;
  disabled: boolean;
  onUpdate: <K extends keyof Settings["vad"]>(key: K, value: Settings["vad"][K]) => void;
}) {
  const { t } = useTranslation();
  const segmentation = recognitionSegmentation(backend, service);

  return (
    <div className="recognition-config-row">
      <div className="recognition-config-title">
        <Clock3 size={17} />
        <span><strong>{t("settings.recognition.segmentation")}</strong></span>
      </div>
      <div className="recognition-config-fields">
        {segmentation === "continuous" ? (
          <div className="cloud-transport-hint" role="note">
            <small>{t("settings.recognition.cloudSegmentationHint")}</small>
          </div>
        ) : (
          <>
            <RangeField
              label={t("settings.recognition.silence")}
              value={vad.silence_seconds}
              min={recognitionSilenceMinimum(backend, service)}
              max={2}
              step={0.1}
              disabled={disabled}
              formatValue={(value) => t("units.seconds", { value: value.toFixed(1) })}
              onCommit={(value) => onUpdate("silence_seconds", value)}
            />
            {segmentation === "server_vad" ? (
              <div className="cloud-transport-hint" role="note">
                <small>{t("settings.recognition.serverVadHint")}</small>
              </div>
            ) : (
              <>
                <RangeField
                  label={t("settings.recognition.maxSegment")}
                  value={vad.max_speech_seconds}
                  min={1}
                  max={30}
                  step={1}
                  disabled={disabled}
                  formatValue={(value) => t("units.seconds", { value })}
                  onCommit={(value) => onUpdate("max_speech_seconds", value)}
                />
                <div className="vad-smart-turn-setting">
                  <PreferenceToggle
                    title={t("settings.recognition.smartTurn")}
                    description={t("settings.recognition.smartTurnDescription")}
                    checked={vad.endpointing === "smart_turn"}
                    disabled={disabled}
                    onChange={(checked) => onUpdate("endpointing", checked ? "smart_turn" : "silence")}
                  />
                </div>
              </>
            )}
          </>
        )}
      </div>
    </div>
  );
}

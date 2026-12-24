import { useTranslation } from "react-i18next";

import type { AudioLevel } from "../../capture/types";
import { AudioLevelRangeField, useAudioLevelMeter } from "./AudioLevelMeterSetting";

export function OtherVoiceLevelSetting({
  level,
  enabled,
  captureRunning,
  threshold,
  disabled,
  onCommit,
}: {
  level?: AudioLevel | null;
  enabled: boolean;
  captureRunning: boolean;
  threshold: number;
  disabled: boolean;
  onCommit: (value: number) => void;
}) {
  const { t } = useTranslation();
  const active = enabled && captureRunning;
  const { meterRef, liveMode, rmsDbfs, speech, meterStyle } = useAudioLevelMeter({
    source: "speaker",
    level,
    active,
    isSpeech: (sample) => sample.speech,
  });
  const status = !enabled
    ? t("settings.audio.otherVoicePreviewDisabled")
    : !captureRunning
      ? t("settings.audio.otherVoicePreviewReady")
      : speech
        ? t("settings.audio.previewThresholdReached")
        : t("settings.audio.otherVoicePreviewListening");

  return (
    <div className={`microphone-level-setting ${speech ? "triggered" : ""}`}>
      <span className="microphone-level-status">{status}</span>
      <AudioLevelRangeField
        label={t("settings.audio.otherVoiceTriggerThreshold")}
        meterLabel={t("settings.audio.otherVoiceLevelMeterLabel")}
        value={threshold}
        disabled={disabled}
        status={status}
        meterRef={meterRef}
        liveMode={liveMode}
        rmsDbfs={rmsDbfs}
        meterStyle={meterStyle}
        onCommit={onCommit}
      />
    </div>
  );
}

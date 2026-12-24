import { useTranslation } from "react-i18next";
import { AudioLines, Square } from "lucide-react";

import type { AudioLevel } from "../../capture/types";
import { AudioLevelRangeField, useAudioLevelMeter } from "./AudioLevelMeterSetting";

export function MicrophoneLevelSetting({
  level,
  enabled,
  captureRunning,
  transcriptionRunning,
  testing,
  busy,
  threshold,
  disabled,
  testDisabled = false,
  onToggleTest,
  onCommit,
}: {
  level?: AudioLevel | null;
  enabled: boolean;
  captureRunning: boolean;
  transcriptionRunning: boolean;
  testing: boolean;
  busy: boolean;
  threshold: number;
  disabled: boolean;
  testDisabled?: boolean;
  onToggleTest: () => void;
  onCommit: (value: number) => void;
}) {
  const { t } = useTranslation();
  const active = captureRunning || testing;
  const { meterRef, liveMode, rmsDbfs, speech, meterStyle } = useAudioLevelMeter({
    source: "microphone",
    level,
    active,
    isSpeech: (sample) => (testing ? sample.rms_dbfs >= threshold : sample.speech),
  });
  const status = !enabled
    ? t("settings.audio.previewDisabled")
    : testing && speech
      ? t("settings.audio.previewThresholdReached")
      : testing
        ? t("settings.audio.previewTesting")
        : captureRunning
          ? t("settings.audio.previewTranscribing")
          : t("settings.audio.previewReady");

  return (
    <div className={`microphone-level-setting ${speech ? "triggered" : ""}`}>
      <div className="microphone-test-control">
        <span className="microphone-level-status">
          {status}
        </span>
        <button
          className="secondary-button microphone-test-button"
          type="button"
          aria-pressed={testing}
          disabled={disabled || testDisabled || !enabled || transcriptionRunning || busy}
          onClick={onToggleTest}
        >
          {testing ? <Square size={14} /> : <AudioLines size={16} />}
          {busy
            ? t("settings.audio.microphoneTestBusy")
            : testing
              ? t("settings.audio.stopMicrophoneTest")
              : t("settings.audio.startMicrophoneTest")}
        </button>
      </div>
      <AudioLevelRangeField
        label={t("settings.audio.triggerThreshold")}
        meterLabel={t("settings.audio.levelMeterLabel")}
        value={threshold}
        disabled={disabled}
        hideValue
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

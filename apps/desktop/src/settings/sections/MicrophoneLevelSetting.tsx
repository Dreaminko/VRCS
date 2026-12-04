import { useEffect, useRef, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { AudioLines, Square } from "lucide-react";

import {
  MAX_MICROPHONE_THRESHOLD_DBFS,
  MIN_MICROPHONE_LEVEL_DBFS,
} from "../../capture/microphone-calibration";
import type { AudioLevel } from "../../capture/types";
import { getAudioLevel, subscribeAudioLevel } from "../../core-client/realtime-state";
import { RangeField } from "../SettingsControls";

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

// Use the threshold slider scale so its marker aligns with the level meter.
function levelPercent(value: number): number {
  return ((clamp(value, MIN_MICROPHONE_LEVEL_DBFS, MAX_MICROPHONE_THRESHOLD_DBFS) - MIN_MICROPHONE_LEVEL_DBFS)
    / (MAX_MICROPHONE_THRESHOLD_DBFS - MIN_MICROPHONE_LEVEL_DBFS)) * 100;
}

function applyMeterElement(element: HTMLSpanElement | null, rmsDbfs: number, peakDbfs: number) {
  if (!element) return;
  element.style.setProperty("--microphone-level-scale", String(levelPercent(rmsDbfs) / 100));
  element.style.setProperty("--microphone-peak", `${levelPercent(peakDbfs)}%`);
  element.setAttribute("aria-valuenow", String(Math.round(rmsDbfs)));
}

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
  const liveMode = level === undefined;
  const meterRef = useRef<HTMLSpanElement>(null);
  const thresholdRef = useRef(threshold);
  thresholdRef.current = threshold;
  const [liveSpeech, setLiveSpeech] = useState(false);

  useEffect(() => {
    if (!liveMode || !active) {
      setLiveSpeech(false);
      if (liveMode) applyMeterElement(meterRef.current, MIN_MICROPHONE_LEVEL_DBFS, MIN_MICROPHONE_LEVEL_DBFS);
      return;
    }
    let rafId: number | null = null;
    let pending: AudioLevel | null = getAudioLevel("microphone");
    const flush = (sample: AudioLevel | null) => {
      const rms = sample ? sample.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      const peak = sample ? sample.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      applyMeterElement(meterRef.current, rms, peak);
      const nextSpeech = Boolean(sample && (testing ? sample.rms_dbfs >= thresholdRef.current : sample.speech));
      setLiveSpeech((previous) => (previous === nextSpeech ? previous : nextSpeech));
    };
    flush(pending);
    const unsubscribe = subscribeAudioLevel("microphone", (next) => {
      pending = next;
      if (rafId !== null) return;
      rafId = requestAnimationFrame(() => {
        rafId = null;
        flush(pending);
      });
    });
    return () => {
      unsubscribe();
      if (rafId !== null) cancelAnimationFrame(rafId);
    };
  }, [active, liveMode, testing]);

  const rmsDbfs = active && level ? level.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const peakDbfs = active && level ? level.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const speech = liveMode
    ? liveSpeech
    : Boolean(active && level && (testing ? level.rms_dbfs >= threshold : level.speech));
  const status = !enabled
    ? t("settings.audio.previewDisabled")
    : testing && speech
      ? t("settings.audio.previewThresholdReached")
      : testing
        ? t("settings.audio.previewTesting")
        : captureRunning
          ? t("settings.audio.previewTranscribing")
          : t("settings.audio.previewReady");
  const meterStyle = liveMode
    ? undefined
    : ({
        "--microphone-level-scale": levelPercent(rmsDbfs) / 100,
        "--microphone-peak": `${levelPercent(peakDbfs)}%`,
      } as CSSProperties);
  const formatDbfs = (value: number) => t("units.dbfs", { value: Math.round(value) });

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
      <RangeField
        label={t("settings.audio.triggerThreshold")}
        value={threshold}
        min={MIN_MICROPHONE_LEVEL_DBFS}
        max={MAX_MICROPHONE_THRESHOLD_DBFS}
        step={1}
        disabled={disabled}
        formatValue={formatDbfs}
        hideValue
        hideBounds
        trackSlot={(
          <span
            ref={meterRef}
            className="microphone-live-track"
            role="meter"
            aria-label={t("settings.audio.levelMeterLabel")}
            aria-valuemin={MIN_MICROPHONE_LEVEL_DBFS}
            aria-valuemax={MAX_MICROPHONE_THRESHOLD_DBFS}
            aria-valuenow={liveMode ? MIN_MICROPHONE_LEVEL_DBFS : Math.round(rmsDbfs)}
            aria-valuetext={status}
            style={meterStyle}
          >
            <span className="microphone-live-fill" aria-hidden="true" />
            <span className="microphone-live-peak" aria-hidden="true" />
          </span>
        )}
        onCommit={onCommit}
      />
    </div>
  );
}

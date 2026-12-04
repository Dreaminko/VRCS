import { useEffect, useRef, useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";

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
  const liveMode = level === undefined;
  const meterRef = useRef<HTMLSpanElement>(null);
  const [liveSpeech, setLiveSpeech] = useState(false);

  useEffect(() => {
    if (!liveMode || !active) {
      setLiveSpeech(false);
      if (liveMode) applyMeterElement(meterRef.current, MIN_MICROPHONE_LEVEL_DBFS, MIN_MICROPHONE_LEVEL_DBFS);
      return;
    }
    let rafId: number | null = null;
    let pending: AudioLevel | null = getAudioLevel("speaker");
    const flush = (sample: AudioLevel | null) => {
      const rms = sample ? sample.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      const peak = sample ? sample.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      applyMeterElement(meterRef.current, rms, peak);
      const nextSpeech = Boolean(sample?.speech);
      setLiveSpeech((previous) => (previous === nextSpeech ? previous : nextSpeech));
    };
    flush(pending);
    const unsubscribe = subscribeAudioLevel("speaker", (next) => {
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
  }, [active, liveMode]);

  const rmsDbfs = active && level ? level.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const peakDbfs = active && level ? level.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const speech = liveMode ? liveSpeech : Boolean(active && level?.speech);
  const status = !enabled
    ? t("settings.audio.otherVoicePreviewDisabled")
    : !captureRunning
      ? t("settings.audio.otherVoicePreviewReady")
      : speech
        ? t("settings.audio.previewThresholdReached")
        : t("settings.audio.otherVoicePreviewListening");
  const meterStyle = liveMode
    ? undefined
    : ({
        "--microphone-level-scale": levelPercent(rmsDbfs) / 100,
        "--microphone-peak": `${levelPercent(peakDbfs)}%`,
      } as CSSProperties);
  const formatDbfs = (value: number) => t("units.dbfs", { value: Math.round(value) });

  return (
    <div className={`microphone-level-setting ${speech ? "triggered" : ""}`}>
      <span className="microphone-level-status">{status}</span>
      <RangeField
        label={t("settings.audio.otherVoiceTriggerThreshold")}
        value={threshold}
        min={MIN_MICROPHONE_LEVEL_DBFS}
        max={MAX_MICROPHONE_THRESHOLD_DBFS}
        step={1}
        disabled={disabled}
        formatValue={formatDbfs}
        hideBounds
        trackSlot={(
          <span
            ref={meterRef}
            className="microphone-live-track"
            role="meter"
            aria-label={t("settings.audio.otherVoiceLevelMeterLabel")}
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

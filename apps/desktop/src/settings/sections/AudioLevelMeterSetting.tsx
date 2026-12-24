import { useEffect, useRef, useState, type CSSProperties, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import {
  MAX_MICROPHONE_THRESHOLD_DBFS,
  MIN_MICROPHONE_LEVEL_DBFS,
} from "../../capture/microphone-calibration";
import type { AudioLevel } from "../../capture/types";
import { getAudioLevel, subscribeAudioLevel } from "../../core-client/realtime-state";
import { RangeField } from "../SettingsControls";

export interface MeterElementLike {
  style: Pick<CSSStyleDeclaration, "setProperty">;
  setAttribute(name: string, value: string): void;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

// Use the threshold slider scale so its marker aligns with the level meter.
export function levelPercent(value: number): number {
  return ((clamp(value, MIN_MICROPHONE_LEVEL_DBFS, MAX_MICROPHONE_THRESHOLD_DBFS) - MIN_MICROPHONE_LEVEL_DBFS)
    / (MAX_MICROPHONE_THRESHOLD_DBFS - MIN_MICROPHONE_LEVEL_DBFS)) * 100;
}

export function applyMeterElement(element: MeterElementLike | null, rmsDbfs: number, peakDbfs: number) {
  if (!element) return;
  element.style.setProperty("--microphone-level-scale", String(levelPercent(rmsDbfs) / 100));
  element.style.setProperty("--microphone-peak", `${levelPercent(peakDbfs)}%`);
  element.setAttribute("aria-valuenow", String(Math.round(rmsDbfs)));
}

export function useAudioLevelMeter({
  source,
  level,
  active,
  isSpeech,
}: {
  source: AudioLevel["source"];
  level?: AudioLevel | null;
  active: boolean;
  isSpeech: (sample: AudioLevel) => boolean;
}) {
  const liveMode = level === undefined;
  const meterRef = useRef<HTMLSpanElement>(null);
  const isSpeechRef = useRef(isSpeech);
  isSpeechRef.current = isSpeech;
  const [liveSpeech, setLiveSpeech] = useState(false);

  useEffect(() => {
    if (!liveMode || !active) {
      setLiveSpeech(false);
      if (liveMode) applyMeterElement(meterRef.current, MIN_MICROPHONE_LEVEL_DBFS, MIN_MICROPHONE_LEVEL_DBFS);
      return;
    }
    let rafId: number | null = null;
    let pending: AudioLevel | null = getAudioLevel(source);
    const flush = (sample: AudioLevel | null) => {
      const rms = sample ? sample.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      const peak = sample ? sample.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
      applyMeterElement(meterRef.current, rms, peak);
      const nextSpeech = Boolean(sample && isSpeechRef.current(sample));
      setLiveSpeech((previous) => (previous === nextSpeech ? previous : nextSpeech));
    };
    flush(pending);
    const unsubscribe = subscribeAudioLevel(source, (next) => {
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
  }, [active, liveMode, source]);

  const rmsDbfs = active && level ? level.rms_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const peakDbfs = active && level ? level.peak_dbfs : MIN_MICROPHONE_LEVEL_DBFS;
  const speech = liveMode ? liveSpeech : Boolean(active && level && isSpeech(level));
  const meterStyle = liveMode
    ? undefined
    : ({
        "--microphone-level-scale": levelPercent(rmsDbfs) / 100,
        "--microphone-peak": `${levelPercent(peakDbfs)}%`,
      } as CSSProperties);

  return {
    meterRef,
    liveMode,
    rmsDbfs,
    speech,
    meterStyle,
  };
}

export function AudioLevelRangeField({
  label,
  meterLabel,
  value,
  disabled,
  hideValue,
  status,
  meterRef,
  liveMode,
  rmsDbfs,
  meterStyle,
  onCommit,
}: {
  label: string;
  meterLabel: string;
  value: number;
  disabled: boolean;
  hideValue?: boolean;
  status: string;
  meterRef: RefObject<HTMLSpanElement | null>;
  liveMode: boolean;
  rmsDbfs: number;
  meterStyle: CSSProperties | undefined;
  onCommit: (value: number) => void;
}) {
  const { t } = useTranslation();
  const formatDbfs = (dbfs: number) => t("units.dbfs", { value: Math.round(dbfs) });

  return (
    <RangeField
      label={label}
      value={value}
      min={MIN_MICROPHONE_LEVEL_DBFS}
      max={MAX_MICROPHONE_THRESHOLD_DBFS}
      step={1}
      disabled={disabled}
      formatValue={formatDbfs}
      hideValue={hideValue}
      hideBounds
      trackSlot={(
        <span
          ref={meterRef}
          className="microphone-live-track"
          role="meter"
          aria-label={meterLabel}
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
  );
}

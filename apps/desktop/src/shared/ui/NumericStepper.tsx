import { ChevronDown, ChevronUp } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

import { isImeComposingEvent } from "../lib/ime";

export function NumericStepperFrame({
  label,
  step = 1,
  unit,
  disabled = false,
  invalid = false,
  canStepUp = true,
  canStepDown = true,
  className,
  onStep,
  children,
}: {
  label: string;
  step?: number;
  unit?: string;
  disabled?: boolean;
  invalid?: boolean;
  canStepUp?: boolean;
  canStepDown?: boolean;
  className?: string;
  onStep: (delta: number) => void;
  children: ReactNode;
}) {
  const stepUnit = unit ?? "";
  const rootClassName = [
    "system-scale-input",
    disabled && "is-disabled",
    invalid && "is-invalid",
    className,
  ].filter(Boolean).join(" ");

  return (
    <div
      className={rootClassName}
      role="group"
      aria-label={label}
    >
      <span className="system-scale-value">
        {children}
        {unit && <em aria-hidden="true">{unit}</em>}
      </span>
      <span className="system-scale-stepper">
        <button
          type="button"
          disabled={disabled || !canStepUp}
          aria-label={`${label} +${step}${stepUnit}`}
          data-tooltip={`+${step}${stepUnit}`}
          onClick={() => {
            if (!disabled) onStep(step);
          }}
        >
          <ChevronUp size={13} strokeWidth={2} />
        </button>
        <button
          type="button"
          disabled={disabled || !canStepDown}
          aria-label={`${label} -${step}${stepUnit}`}
          data-tooltip={`-${step}${stepUnit}`}
          onClick={() => {
            if (!disabled) onStep(-step);
          }}
        >
          <ChevronDown size={13} strokeWidth={2} />
        </button>
      </span>
    </div>
  );
}

export function NumericStepperInput({
  id,
  label,
  value,
  min,
  max,
  step = 1,
  unit,
  fallback,
  disabled = false,
  className,
  commitMode = "change",
  invalidMode = "clamp",
  onChange,
}: {
  id?: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  fallback?: number;
  disabled?: boolean;
  className?: string;
  commitMode?: "change" | "blur";
  invalidMode?: "clamp" | "revert";
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  const pattern = min < 0 ? /^-?\d+$/ : /^\d+$/;
  const trimmedDraft = draft.trim();
  const parsedDraft = pattern.test(trimmedDraft) ? Number(trimmedDraft) : Number.NaN;
  const effectiveValue = commitMode === "blur"
    && Number.isFinite(parsedDraft)
    && parsedDraft >= min
    && parsedDraft <= max
    ? parsedDraft
    : value;

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (next: number) => {
    const clamped = Math.min(max, Math.max(min, Math.round(next)));
    setDraft(String(clamped));
    if (clamped !== value) {
      onChange(clamped);
    }
  };

  const stepBy = (delta: number) => {
    if (disabled) return;
    commit(effectiveValue + delta);
  };

  return (
    <NumericStepperFrame
      label={label}
      step={step}
      unit={unit}
      disabled={disabled}
      className={className}
      canStepUp={effectiveValue < max}
      canStepDown={effectiveValue > min}
      onStep={stepBy}
    >
      <input
        id={id}
        type="number"
        inputMode="numeric"
        min={min}
        max={max}
        step={step}
        value={draft}
        disabled={disabled}
        aria-label={label}
        onChange={(event) => {
          const raw = event.target.value;
          setDraft(raw);
          if (commitMode === "blur") return;
          const trimmed = raw.trim();
          if (!pattern.test(trimmed)) return;
          const parsed = Number(trimmed);
          if (parsed >= min && parsed <= max) {
            onChange(parsed);
          }
        }}
        onBlur={() => {
          const trimmed = draft.trim();
          if (invalidMode === "revert") {
            const parsed = pattern.test(trimmed) ? Number(trimmed) : Number.NaN;
            if (!Number.isInteger(parsed) || parsed < min || parsed > max) {
              setDraft(String(value));
              return;
            }
            setDraft(String(parsed));
            if (parsed !== value) onChange(parsed);
            return;
          }
          const parsed = Number(trimmed);
          commit(trimmed !== "" && Number.isFinite(parsed) ? parsed : (fallback ?? value));
        }}
        onKeyDown={(event) => {
          if (isImeComposingEvent(event)) return;
          if (event.key === "ArrowUp" || event.key === "ArrowDown") {
            event.preventDefault();
            stepBy(event.key === "ArrowUp" ? step : -step);
          }
          if (event.key === "Enter") {
            event.preventDefault();
            event.currentTarget.blur();
          }
        }}
      />
    </NumericStepperFrame>
  );
}

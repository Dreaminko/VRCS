import { ChevronDown, ChevronUp } from "lucide-react";
import { useEffect, useState } from "react";

export function NumericTextField({
  label,
  value,
  min,
  max,
  fallback,
  disabled,
  allowNegative = false,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  fallback: number;
  disabled: boolean;
  allowNegative?: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  const pattern = allowNegative ? /^-?\d+$/ : /^\d+$/;

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (raw: string) => {
    const trimmed = raw.trim();
    const next = pattern.test(trimmed)
      ? Math.min(max, Math.max(min, Number(trimmed)))
      : fallback;
    setDraft(String(next));
    onChange(next);
  };

  return (
    <label className="field cloud-text-field">
      <span>{label}</span>
      <input
        type="text"
        inputMode="numeric"
        spellCheck={false}
        value={draft}
        disabled={disabled}
        onChange={(event) => {
          const raw = event.target.value;
          setDraft(raw);
          const trimmed = raw.trim();
          if (!pattern.test(trimmed)) return;
          const parsed = Number(trimmed);
          if (parsed >= min && parsed <= max) {
            onChange(parsed);
          }
        }}
        onBlur={() => commit(draft)}
      />
    </label>
  );
}

export function NumericStepperField({
  id,
  label,
  value,
  min,
  max,
  step = 1,
  fallback,
  disabled,
  onChange,
}: {
  id: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  fallback: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (next: number) => {
    const clamped = Math.min(max, Math.max(min, Math.round(next)));
    setDraft(String(clamped));
    onChange(clamped);
  };

  const stepBy = (delta: number) => {
    if (disabled) return;
    commit(value + delta);
  };

  return (
    <div className="field">
      <span>{label}</span>
      <div
        className={disabled ? "system-scale-input custom-llama-stepper-input is-disabled" : "system-scale-input custom-llama-stepper-input"}
        role="group"
        aria-label={label}
      >
        <span className="system-scale-value">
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
              const trimmed = raw.trim();
              if (!/^\d+$/.test(trimmed)) return;
              const parsed = Number(trimmed);
              if (parsed >= min && parsed <= max) {
                onChange(parsed);
              }
            }}
            onBlur={() => {
              const trimmed = draft.trim();
              const parsed = Number(trimmed);
              commit(trimmed !== "" && Number.isFinite(parsed) ? parsed : fallback);
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                event.preventDefault();
                stepBy(event.key === "ArrowUp" ? step : -step);
              }
              if (event.key === "Enter") {
                event.currentTarget.blur();
              }
            }}
          />
        </span>
        <span className="system-scale-stepper">
          <button
            type="button"
            disabled={disabled || value >= max}
            aria-label={`${label} +${step}`}
            onClick={() => stepBy(step)}
          >
            <ChevronUp size={13} strokeWidth={2} />
          </button>
          <button
            type="button"
            disabled={disabled || value <= min}
            aria-label={`${label} -${step}`}
            onClick={() => stepBy(-step)}
          >
            <ChevronDown size={13} strokeWidth={2} />
          </button>
        </span>
      </div>
    </div>
  );
}

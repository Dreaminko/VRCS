import { NumericStepperInput } from "../../shared/ui/NumericStepper";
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
  return (
    <div className="field">
      <span>{label}</span>
      <NumericStepperInput
        id={id}
        className="custom-llama-stepper-input"
        label={label}
        value={value}
        min={min}
        max={max}
        step={step}
        fallback={fallback}
        disabled={disabled}
        onChange={onChange}
      />
    </div>
  );
}

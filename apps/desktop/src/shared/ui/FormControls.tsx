import { useEffect, useRef, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, ChevronUp, TriangleAlert } from "lucide-react";

import { DropdownField } from "./DropdownField";
import type { DropdownOption } from "./DropdownField";

export function PreferenceToggle({ title, description, tooltip, hideLabel = false, className, checked, disabled, onChange }: {
  title: string;
  description?: string;
  tooltip?: string;
  hideLabel?: boolean;
  className?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const rowClassName = ["settings-toggle-row", disabled && "disabled", className]
    .filter(Boolean)
    .join(" ");
  return (
    <div
      className={rowClassName}
      data-tooltip={tooltip}
      onClick={!disabled && !hideLabel ? (event) => {
        if (event.target instanceof Element && event.target.closest("button, a")) return;
        onChange(!checked);
      } : undefined}
    >
      {!hideLabel && <span className="settings-toggle-copy">
        <strong>{title}</strong>
        {description && <small>{description}</small>}
      </span>}
      <button
        className="settings-switch-button"
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={title}
        aria-description={tooltip}
        disabled={disabled}
        onClick={() => onChange(!checked)}
      >
        <span className="switch-track" aria-hidden="true"><span /></span>
      </button>
    </div>
  );
}

export function Select({ label, helper, value, values = [], options, disabled = false, invalid = false, warningTooltip, floating, hideLabel = false, placeholder, onChange }: {
  label: string;
  helper?: string;
  value: string;
  values?: readonly string[];
  options?: DropdownOption[];
  disabled?: boolean;
  invalid?: boolean;
  warningTooltip?: string;
  floating?: "page" | "dialog";
  hideLabel?: boolean;
  placeholder?: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="field">
      {!hideLabel && (
        <span className={warningTooltip ? "field-label-with-status" : undefined}>
          <span>{label}</span>
          {warningTooltip && (
            <button
              type="button"
              className="field-warning-indicator"
              aria-label={`${label}: ${warningTooltip}`}
              aria-description={warningTooltip}
              data-tooltip={warningTooltip}
              data-tooltip-prose=""
            >
              <TriangleAlert size={14} strokeWidth={2.1} aria-hidden="true" />
            </button>
          )}
        </span>
      )}
      <DropdownField
        label={label}
        value={value}
        options={options ?? values.map((item) => ({ value: item, label: item }))}
        disabled={disabled}
        invalid={invalid}
        floating={Boolean(floating)}
        floatingLayer={floating}
        placeholder={placeholder}
        onChange={onChange}
      />
      {helper && <small>{helper}</small>}
    </div>
  );
}

export function RangeField({ label, value, min, max, step, disabled, formatValue, onCommit, onPreview, hideLabel = false, hideValue, hideBounds, trackSlot }: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  disabled: boolean;
  formatValue: (value: number) => string;
  onCommit: (value: number) => void;
  onPreview?: (value: number) => void;
  hideLabel?: boolean;
  hideValue?: boolean;
  hideBounds?: boolean;
  trackSlot?: ReactNode;
}) {
  const { t } = useTranslation();
  const [draftValue, setDraftValue] = useState(value);
  const draftValueRef = useRef(value);
  const committedValueRef = useRef(value);
  const progress = ((draftValue - min) / (max - min)) * 100;

  useEffect(() => {
    draftValueRef.current = value;
    committedValueRef.current = value;
    setDraftValue(value);
  }, [value]);

  const commit = () => {
    const next = draftValueRef.current;
    if (next === committedValueRef.current) return;
    committedValueRef.current = next;
    onCommit(next);
  };

  return (
    <label className={`range-field ${disabled ? "disabled" : ""}`}>
      <span className={`range-field-header ${hideLabel ? "value-only" : ""}`}>
        {!hideLabel && <span>{label}</span>}
        {!hideValue && <output aria-label={t("common.currentValue", { label })}>{formatValue(draftValue)}</output>}
      </span>
      <span className={`range-input-wrap${trackSlot ? " range-input-wrap-meter" : ""}`}>
        {trackSlot}
        <input
          className="range-input"
          type="range"
          min={min}
          max={max}
          step={step}
          value={draftValue}
          disabled={disabled}
          aria-label={label}
          aria-valuetext={formatValue(draftValue)}
          style={{ "--range-progress": `${progress}%` } as CSSProperties}
          onChange={(event) => {
            const next = Number(event.target.value);
            draftValueRef.current = next;
            setDraftValue(next);
            onPreview?.(next);
          }}
          onPointerUp={commit}
          onPointerCancel={commit}
          onKeyUp={commit}
          onBlur={commit}
        />
      </span>
      {!hideBounds && (
        <span className="range-bounds" aria-hidden="true">
          <span>{formatValue(min)}</span>
          <span>{formatValue(max)}</span>
        </span>
      )}
    </label>
  );
}

export function NumericStepperInput({
  label,
  value,
  min,
  max,
  step = 1,
  unit,
  disabled = false,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  disabled?: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));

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
    commit(value + delta);
  };

  const stepUnit = unit ?? "";

  return (
    <div
      className={`system-scale-input${disabled ? " is-disabled" : ""}`}
      role="group"
      aria-label={label}
    >
      <span className="system-scale-value">
        <input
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
            commit(trimmed !== "" && Number.isFinite(parsed) ? parsed : value);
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
        {unit && <em aria-hidden="true">{unit}</em>}
      </span>
      <span className="system-scale-stepper">
        <button
          type="button"
          disabled={disabled || value >= max}
          aria-label={`${label} +${step}${stepUnit}`}
          data-tooltip={`+${step}${stepUnit}`}
          onClick={() => stepBy(step)}
        >
          <ChevronUp size={13} strokeWidth={2} />
        </button>
        <button
          type="button"
          disabled={disabled || value <= min}
          aria-label={`${label} -${step}${stepUnit}`}
          data-tooltip={`-${step}${stepUnit}`}
          onClick={() => stepBy(-step)}
        >
          <ChevronDown size={13} strokeWidth={2} />
        </button>
      </span>
    </div>
  );
}

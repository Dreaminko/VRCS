import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ApiModelDetails } from "../providers/types";
import { normalizeReasoningControlForModel, reasoningOptionsForModel } from "../translation/translation-thinking";
import type { ReasoningSetting } from "../translation/translation-thinking";
import { PreferenceToggle, Select } from "./SettingsControls";
import { NumericStepperFrame } from "../shared/ui/NumericStepper";
import { isImeComposingEvent } from "../shared/lib/ime";

export function ReasoningControlField({ provider, model, details, thinkingEnabled, value, disabled = false, floatingLayer, onChange }: {
  provider?: string;
  model: string;
  details?: ApiModelDetails;
  thinkingEnabled: boolean;
  value?: ReasoningSetting | null;
  disabled?: boolean;
  floatingLayer?: "page" | "dialog";
  onChange: (patch: { thinking_enabled?: boolean; reasoning_control?: ReasoningSetting | null }) => void;
}) {
  const { t } = useTranslation();
  const options = reasoningOptionsForModel(provider, model, details);
  const [budgetText, setBudgetText] = useState("");
  const [invalidBudget, setInvalidBudget] = useState(false);
  useEffect(() => {
    setBudgetText(value?.type === "budget_tokens" && value.value !== -1 ? String(value.value) : "");
    setInvalidBudget(false);
  }, [value?.type, value?.value]);
  const active = thinkingEnabled || options.thinking === "hide_only";
  const valid = !value || normalizeReasoningControlForModel(provider, model, value, details) != null;
  const adjustable = options.efforts.length > 0 || options.budget != null;
  const showStrength = (active || !valid) && Boolean(adjustable || value);
  const selected = value?.type === "effort" ? `effort:${value.value}` : value?.type === "budget_tokens" ? value.value === -1 ? "automatic" : "budget" : "default";
  if (!provider || !model) return null;
  if (options.thinking === "unsupported" && !adjustable && !value) {
    return details?.reasoning?.supported === false ? null : <small>{t("settings.reasoning.unknown")}</small>;
  }
  return <div className={`field reasoning-control-field ${options.thinking === "disable_supported" ? "reasoning-control-paired" : ""}`}>
    {options.thinking === "disable_supported" && <PreferenceToggle title={t("settings.translation.thinkingMode")}
      checked={thinkingEnabled} disabled={disabled} onChange={(thinking_enabled) => onChange({ thinking_enabled })} />}
    {options.thinking === "hide_only" && <small>{t("settings.reasoning.mandatory")}</small>}
    {showStrength && <>
      <Select label={t("settings.reasoning.strength")} value={selected} disabled={disabled} floating={floatingLayer}
        options={[
          { value: "default", label: t("settings.reasoning.applicationDefault") },
          ...options.efforts.map((effort) => ({ value: `effort:${effort}`, label: t(`settings.reasoning.efforts.${effort}`, { defaultValue: effort }) })),
          ...(options.budget ? [{ value: "budget", label: t("settings.reasoning.budget") }] : []),
          ...(options.budget?.dynamic ? [{ value: "automatic", label: t("settings.reasoning.automatic") }] : []),
          ...(!valid ? [{ value: selected, label: t("settings.reasoning.unavailable") }] : []),
        ]}
        onChange={(next) => onChange({ reasoning_control: next.startsWith("effort:") ? { type: "effort", value: next.slice(7) }
          : next === "budget" ? { type: "budget_tokens", value: options.budget?.min ?? 1 }
          : next === "automatic" ? { type: "budget_tokens", value: -1 } : null })} />
      {selected === "budget" && options.budget && (() => {
        const budget = options.budget;
        const maxBudget = budget.max ?? undefined;
        const trimmedBudget = budgetText.trim();
        const parsedBudget = trimmedBudget !== "" ? Number(trimmedBudget) : Number.NaN;
        const baseBudget = Number.isFinite(parsedBudget)
          ? parsedBudget
          : value?.type === "budget_tokens" && value.value !== -1
            ? value.value
            : budget.min;
        const canStepUp = maxBudget === undefined || !Number.isFinite(parsedBudget) || parsedBudget < maxBudget;
        const canStepDown = !Number.isFinite(parsedBudget) || parsedBudget > budget.min;
        const stepBudget = (delta: number) => {
          const next = Math.min(maxBudget ?? Number.POSITIVE_INFINITY, Math.max(budget.min, Math.round(baseBudget + delta)));
          setInvalidBudget(false);
          setBudgetText(String(next));
          onChange({ reasoning_control: { type: "budget_tokens", value: next } });
        };
        return <div className="field reasoning-control-budget">
          <span>{t("settings.reasoning.budgetTokens")}</span>
          <NumericStepperFrame
            label={t("settings.reasoning.budgetTokens")}
            step={1}
            disabled={disabled}
            invalid={invalidBudget}
            canStepUp={canStepUp}
            canStepDown={canStepDown}
            className="is-full-width"
            onStep={stepBudget}
          >
            <input type="number" inputMode="numeric" aria-label={t("settings.reasoning.budgetTokens")} min={budget.min} max={maxBudget}
              step={1} value={budgetText} disabled={disabled} aria-invalid={invalidBudget}
              onChange={(event) => { setInvalidBudget(false); setBudgetText(event.target.value); }}
              onBlur={() => {
                const next: ReasoningSetting = { type: "budget_tokens", value: Number(budgetText) };
                if (budgetText && normalizeReasoningControlForModel(provider, model, next, details)) onChange({ reasoning_control: next });
                else setInvalidBudget(true);
              }}
              onKeyDown={(event) => {
                if (isImeComposingEvent(event)) return;
                if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                  event.preventDefault();
                  stepBudget(event.key === "ArrowUp" ? 1 : -1);
                }
                if (event.key === "Enter") {
                  event.preventDefault();
                  event.currentTarget.blur();
                }
              }} />
          </NumericStepperFrame>
          <small>{t("settings.reasoning.budgetRange", { min: budget.min, max: budget.max ?? "—" })}</small>
          {invalidBudget && <small role="alert">{t("settings.reasoning.invalidBudget")}</small>}
        </div>;
      })()}
      {!valid && <small role="alert">{t("settings.reasoning.unavailable")}</small>}
    </>}
  </div>;
}

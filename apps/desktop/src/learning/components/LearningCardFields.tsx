import type { CustomCardTemplate } from "../types";

export function CardField({
  label,
  value,
  maxLength,
  disabled,
  onChange,
}: {
  label: string;
  value: string;
  maxLength?: number;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <label className="learning-field">
      <span>{label}</span>
      <input value={value} maxLength={maxLength} disabled={disabled} onChange={(event) => onChange(event.target.value)} />
    </label>
  );
}

export function CardTextArea({
  label,
  value,
  maxLength,
  disabled,
  onChange,
}: {
  label: string;
  value: string;
  maxLength?: number;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <label className="learning-field learning-field-wide">
      <span>{label}</span>
      <textarea value={value} maxLength={maxLength} disabled={disabled} onChange={(event) => onChange(event.target.value)} />
    </label>
  );
}

export function cardTypeOptions(t: (key: string) => string, customTemplates: readonly CustomCardTemplate[]) {
  return [
    { value: "vocabulary", label: t("learning.card.types.vocabulary") },
    { value: "sentence", label: t("learning.card.types.sentence") },
    { value: "word_for_word_breakdown", label: t("learning.card.types.wordForWordBreakdown") },
    { value: "fill_blank", label: t("learning.card.types.fillBlank") },
    ...customTemplates.map((custom) => ({
      value: `custom:${custom.id}`,
      label: custom.name,
    })),
  ];
}

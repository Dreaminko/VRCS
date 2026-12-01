import { ArrowDown, ArrowUp, Plus, Star, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import {
  TRANSLATION_LANGUAGE_CODES,
  localizedLanguageName,
} from "../../translation/translation-languages";

export function LearningLanguagePresetField({
  label,
  hint,
  languages,
  defaultLanguage,
  fallbackValue,
  fallbackLabel,
  onChange,
}: {
  label: string;
  hint?: string;
  languages: string[];
  defaultLanguage: string;
  fallbackValue: "auto" | "ui";
  fallbackLabel: string;
  onChange: (languages: string[], defaultLanguage: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const labelFor = (code: string) => localizedLanguageName(code, locale);

  const addLanguage = () => {
    const used = new Set(languages);
    const nextCode = TRANSLATION_LANGUAGE_CODES.find((code) => !used.has(code));
    if (!nextCode) return;
    const next = [...languages, nextCode];
    const nextDefault = defaultLanguage === fallbackValue ? nextCode : defaultLanguage;
    onChange(next, nextDefault);
  };

  const replaceLanguage = (index: number, nextCode: string) => {
    const prevCode = languages[index];
    if (!nextCode || nextCode === prevCode || languages.includes(nextCode)) return;
    const next = languages.map((code, i) => (i === index ? nextCode : code));
    const nextDefault = defaultLanguage === prevCode ? nextCode : defaultLanguage;
    onChange(next, nextDefault);
  };

  const moveLanguage = (index: number, offset: number) => {
    const target = index + offset;
    if (target < 0 || target >= languages.length) return;
    const next = [...languages];
    [next[index], next[target]] = [next[target], next[index]];
    onChange(next, defaultLanguage);
  };

  const removeLanguage = (code: string) => {
    const next = languages.filter((item) => item !== code);
    const nextDefault = defaultLanguage === code
      ? (next[0] ?? fallbackValue)
      : defaultLanguage;
    onChange(next, nextDefault);
  };

  const setDefault = (code: string) => {
    if (code !== defaultLanguage) onChange(languages, code);
  };

  return (
    <section className="translation-route-group learning-language-preset-field">
      <header className="translation-route-group-header learning-route-group-header">
        <div>
          <strong>{label}</strong>
          {hint && <small>{hint}</small>}
        </div>
        {languages.length > 0 && defaultLanguage !== fallbackValue && (
          <button
            className="asr-language-clear"
            type="button"
            onClick={() => setDefault(fallbackValue)}
          >
            {fallbackLabel}
          </button>
        )}
      </header>
      <div className="translation-route-list">
        {languages.length === 0 ? (
          <div className="learning-route-empty">{fallbackLabel}</div>
        ) : (
          languages.map((code, index) => {
            const isDefault = defaultLanguage === code;
            const selectableCodes = TRANSLATION_LANGUAGE_CODES.filter(
              (candidate) => candidate === code || !languages.includes(candidate),
            );
            return (
              <div className="translation-route-row" key={code}>
                <button
                  type="button"
                  className={`translation-route-rank learning-route-default${isDefault ? " is-default" : ""}`}
                  aria-pressed={isDefault}
                  aria-label={isDefault
                    ? t("learning.ai.defaultSelected", { language: labelFor(code) })
                    : t("learning.ai.setDefault", { language: labelFor(code) })}
                  data-tooltip={isDefault
                    ? t("learning.ai.defaultBadge")
                    : t("learning.ai.setDefault", { language: labelFor(code) })}
                  onClick={() => setDefault(code)}
                >
                  <Star size={14} aria-hidden="true" fill={isDefault ? "currentColor" : "none"} />
                </button>
                <LanguagePicker
                  compact
                  floating
                  label={label}
                  value={code}
                  languageCodes={selectableCodes}
                  onChange={(nextCode) => replaceLanguage(index, nextCode)}
                />
                <div className="translation-route-actions">
                  <button
                    type="button"
                    aria-label={t("settings.translation.moveUp")}
                    data-tooltip={t("settings.translation.moveUp")}
                    disabled={index === 0}
                    onClick={() => moveLanguage(index, -1)}
                  >
                    <ArrowUp size={14} />
                  </button>
                  <button
                    type="button"
                    aria-label={t("settings.translation.moveDown")}
                    data-tooltip={t("settings.translation.moveDown")}
                    disabled={index === languages.length - 1}
                    onClick={() => moveLanguage(index, 1)}
                  >
                    <ArrowDown size={14} />
                  </button>
                  <button
                    type="button"
                    aria-label={t("common.delete")}
                    data-tooltip={t("common.delete")}
                    onClick={() => removeLanguage(code)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
      <button
        className="secondary-button translation-route-add"
        type="button"
        disabled={languages.length >= TRANSLATION_LANGUAGE_CODES.length}
        onClick={addLanguage}
      >
        <Plus size={14} />
        {t("learning.ai.addLanguage")}
      </button>
    </section>
  );
}

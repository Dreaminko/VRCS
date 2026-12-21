import { useRef } from "react";
import { ArrowDown, ArrowUp, Plus, Star, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { useUndoToast } from "../../shared/ui/UndoToast";
import { restoreListItemAtIndex } from "../../shared/ui/undo-list";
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
  const { showUndoToast } = useUndoToast();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const labelFor = (code: string) => localizedLanguageName(code, locale);
  const languagesRef = useRef(languages);
  const defaultLanguageRef = useRef(defaultLanguage);
  const fallbackValueRef = useRef(fallbackValue);
  const onChangeRef = useRef(onChange);
  languagesRef.current = languages;
  defaultLanguageRef.current = defaultLanguage;
  fallbackValueRef.current = fallbackValue;
  onChangeRef.current = onChange;
  const animatedList = useAnimatedList(languages);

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
    animatedList.scheduleRemove(code, () => {
      const latest = languagesRef.current;
      const removedIndex = latest.findIndex((item) => item === code);
      if (removedIndex === -1) return;
      const wasDefault = defaultLanguageRef.current === code;
      const next = latest.filter((item) => item !== code);
      const nextDefault = wasDefault
        ? (next[0] ?? fallbackValueRef.current)
        : defaultLanguageRef.current;
      onChangeRef.current(next, nextDefault);
      showUndoToast({
        message: t("learning.ai.languageRemovedToast", { language: labelFor(code) }),
        onUndo: () => {
          const current = languagesRef.current;
          const nextLanguages = restoreListItemAtIndex(
            current,
            code,
            removedIndex,
            (item) => item === code,
            TRANSLATION_LANGUAGE_CODES.length,
          );
          if (nextLanguages !== current) {
            const restoredDefault = wasDefault ? code : defaultLanguageRef.current;
            onChangeRef.current(nextLanguages, restoredDefault);
          }
        },
      });
    });
  };

  const setDefault = (code: string) => {
    if (code !== defaultLanguage) onChange(languages, code);
  };

  const isFallbackDefault = defaultLanguage === fallbackValue;

  return (
    <section className="translation-route-group learning-language-preset-field" ref={animatedList.bindContainerRef}>
      <header className="translation-route-group-header learning-route-group-header">
        <div className="learning-route-group-title-row">
          <strong>{label}</strong>
          {languages.length > 0 && (
            <button
              className={`learning-route-fallback${isFallbackDefault ? " is-active" : ""}`}
              type="button"
              aria-pressed={isFallbackDefault}
              onClick={() => setDefault(fallbackValue)}
            >
              {fallbackLabel}
            </button>
          )}
        </div>
        {hint && <small>{hint}</small>}
      </header>
      <div className="translation-route-list">
        {languages.length === 0 ? (
          <div className="learning-route-empty">
            <span>{fallbackLabel}</span>
            <span className="learning-route-empty-badge">{t("learning.ai.defaultBadge")}</span>
          </div>
        ) : (
          languages.map((code, index) => {
            const isDefault = defaultLanguage === code;
            const removing = animatedList.isRemoving(code);
            const selectableCodes = TRANSLATION_LANGUAGE_CODES.filter(
              (candidate) => candidate === code || !languages.includes(candidate),
            );
            return (
              <div
                className={removing ? "translation-route-row is-removing" : "translation-route-row"}
                key={code}
                ref={animatedList.bindItemRef(code)}
              >
                <button
                  type="button"
                  className={`translation-route-rank learning-route-default${isDefault ? " is-default" : ""}`}
                  disabled={removing}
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
                  disabled={removing}
                  onChange={(nextCode) => replaceLanguage(index, nextCode)}
                />
                <div className="translation-route-actions">
                  <button
                    type="button"
                    aria-label={t("settings.translation.moveUp")}
                    data-tooltip={t("settings.translation.moveUp")}
                    disabled={removing || index === 0}
                    onClick={() => moveLanguage(index, -1)}
                  >
                    <ArrowUp size={14} />
                  </button>
                  <button
                    type="button"
                    aria-label={t("settings.translation.moveDown")}
                    data-tooltip={t("settings.translation.moveDown")}
                    disabled={removing || index === languages.length - 1}
                    onClick={() => moveLanguage(index, 1)}
                  >
                    <ArrowDown size={14} />
                  </button>
                  <button
                    type="button"
                    aria-label={t("common.delete")}
                    data-tooltip={t("common.delete")}
                    disabled={removing}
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
        ref={animatedList.bindItemRef("__add__")}
        disabled={languages.length >= TRANSLATION_LANGUAGE_CODES.length}
        onClick={addLanguage}
      >
        <Plus size={14} />
        {t("learning.ai.addLanguage")}
      </button>
    </section>
  );
}

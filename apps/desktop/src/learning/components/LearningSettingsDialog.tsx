import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import { SettingsDialog } from "../../settings/components/SettingsDialog";
import { PreferenceToggle } from "../../settings/SettingsControls";
import { DropdownField } from "../../shared/ui/DropdownField";
import { useLearningAiConfiguration } from "../hooks/useLearningAiConfiguration";
import { CardTemplateLayoutEditor } from "./CardTemplateLayoutEditor";
import { LearningLanguagePresetField } from "./LearningLanguagePresetField";

export function LearningSettingsDialog({
  open,
  mode = "preferences",
  initialTemplateKey,
  returnFocusRef,
  onClose,
}: {
  open: boolean;
  mode?: "preferences" | "templates";
  initialTemplateKey?: string;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ai = useLearningAiConfiguration();
  const isTemplates = mode === "templates";
  const title = t(isTemplates ? "learning.card.templates.title" : "learning.settings.title");

  return (
    <SettingsDialog
      open={open}
      label={title}
      saving={false}
      returnFocusRef={returnFocusRef}
      className="learning-settings-dialog"
      autoFocus
      onClose={onClose}
    >
      <div className="api-profile-editor">
        <div className="api-profile-editor-heading">
          <strong>{title}</strong>
          {!isTemplates && (
            <p className="learning-settings-dialog-description">{t("learning.settings.description")}</p>
          )}
        </div>
        <div className="api-profile-editor-content learning-settings-dialog-body">
          {isTemplates ? (
            <CardTemplateLayoutEditor initialTemplateKey={initialTemplateKey} />
          ) : (
            <>
              <div className="learning-settings-language-groups">
                <LearningLanguagePresetField
                  label={t("learning.ai.speaking")}
                  hint={t("learning.ai.speakingHint")}
                  languages={ai.speakingLanguages}
                  defaultLanguage={ai.defaultSpeakingLanguage}
                  fallbackValue="auto"
                  fallbackLabel={t("learning.ai.autoSpeaking")}
                  onChange={ai.setSpeakingConfig}
                />
                <LearningLanguagePresetField
                  label={t("learning.ai.explainIn")}
                  hint={t("learning.ai.explainInHint")}
                  languages={ai.explainInLanguages}
                  defaultLanguage={ai.explanationLanguagePreference}
                  fallbackValue="ui"
                  fallbackLabel={t("learning.ai.followUiLanguage")}
                  onChange={ai.setExplainInConfig}
                />
              </div>
              <div className="field">
                <span>{t("learning.ai.explanationLevel")}</span>
                <DropdownField
                  floating
                  floatingLayer="dialog"
                  label={t("learning.ai.explanationLevel")}
                  value={ai.preferences.explanationLevel}
                  options={[
                    { value: "beginner", label: t("learning.ai.levels.beginner") },
                    { value: "intermediate", label: t("learning.ai.levels.intermediate") },
                    { value: "advanced", label: t("learning.ai.levels.advanced") },
                  ]}
                  onChange={ai.setExplanationLevel}
                />
              </div>
              <div className="settings-toggle-list learning-settings-toggle">
                <PreferenceToggle
                  title={t("learning.settings.showOriginalSource")}
                  description={t("learning.settings.showOriginalSourceDescription")}
                  checked={ai.preferences.showOriginalSource}
                  disabled={false}
                  onChange={ai.setShowOriginalSource}
                />
              </div>
            </>
          )}
        </div>
        <div className="api-profile-editor-actions">
          <button className="primary-button" type="button" onClick={onClose}>
            {t("common.close")}
          </button>
        </div>
      </div>
    </SettingsDialog>
  );
}

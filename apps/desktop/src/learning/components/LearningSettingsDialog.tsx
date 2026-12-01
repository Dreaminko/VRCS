import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import { SettingsDialog } from "../../settings/components/SettingsDialog";
import { DropdownField } from "../../shared/ui/DropdownField";
import { useLearningAiConfiguration } from "../hooks/useLearningAiConfiguration";
import { LearningLanguagePresetField } from "./LearningLanguagePresetField";

export function LearningSettingsDialog({
  open,
  returnFocusRef,
  onClose,
}: {
  open: boolean;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ai = useLearningAiConfiguration();

  return (
    <SettingsDialog
      open={open}
      label={t("learning.settings.title")}
      saving={false}
      returnFocusRef={returnFocusRef}
      className="learning-settings-dialog"
      autoFocus
      onClose={onClose}
    >
      <div className="api-profile-editor">
        <div className="api-profile-editor-heading">
          <strong>{t("learning.settings.title")}</strong>
          <p className="learning-settings-dialog-description">{t("learning.settings.description")}</p>
        </div>
        <div className="api-profile-editor-content learning-settings-dialog-body">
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

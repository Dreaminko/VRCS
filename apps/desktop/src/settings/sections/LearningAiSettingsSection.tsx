import { Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";

import { DropdownField } from "../../shared/ui/DropdownField";
import { PreferenceToggle } from "../SettingsControls";
import { useLearningAiConfiguration } from "../../learning/hooks/useLearningAiConfiguration";
import { LearningLanguagePresetField } from "../../learning/components/LearningLanguagePresetField";
import type { Settings } from "../types";

export function LearningAiSettingsSection({ settings }: {
  settings?: Settings;
}) {
  const { t } = useTranslation();
  const ai = useLearningAiConfiguration(settings);
  return (
    <section className="learning-settings-group learning-ai-settings" aria-labelledby="learning-ai-settings-title">
      <div className="section-heading">
        <div>
          <Sparkles size={18} />
          <h3 id="learning-ai-settings-title">{t("learning.ai.title")}</h3>
        </div>
      </div>
      <div className="learning-ai-settings-grid">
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
        <div className="field">
          <span>{t("learning.ai.explanationLevel")}</span>
          <DropdownField
            label={t("learning.ai.explanationLevel")}
            value={ai.preferences.explanationLevel}
            options={explanationLevelOptions(t)}
            onChange={ai.setExplanationLevel}
          />
        </div>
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

    </section>
  );
}

function explanationLevelOptions(t: (key: string) => string) {
  return [
    { value: "beginner", label: t("learning.ai.levels.beginner") },
    { value: "intermediate", label: t("learning.ai.levels.intermediate") },
    { value: "advanced", label: t("learning.ai.levels.advanced") },
  ];
}

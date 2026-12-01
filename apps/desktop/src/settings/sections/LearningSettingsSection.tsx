import type { RefObject } from "react";
import { CreditCard, GraduationCap } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { DictionarySource } from "../../dictionary/types";
import { CardTemplateLayoutEditor } from "../../learning/components/CardTemplateLayoutEditor";
import { DictionarySettingsSection } from "./DictionarySettingsSection";
import { LearningAiSettingsSection } from "./LearningAiSettingsSection";
import type { Settings } from "../types";

export function LearningSettingsSection({
  settings,
  locale,
  selectionLookupEnabled,
  dictionaries,
  dictionaryBusy,
  dictionaryMessage,
  dictionaryMessageError = false,
  dictionaryProgress,
  dictionaryFileRef,
  onSelectionLookupChange,
  onChooseDictionary,
  onRemoveDictionary,
}: {
  settings: Settings;
  locale: string;
  selectionLookupEnabled: boolean;
  dictionaries: DictionarySource[];
  dictionaryBusy: boolean;
  dictionaryMessage: string;
  dictionaryMessageError?: boolean;
  dictionaryProgress: number | null;
  dictionaryFileRef: RefObject<HTMLInputElement | null>;
  onSelectionLookupChange: (enabled: boolean) => void;
  onChooseDictionary: (file?: File) => Promise<void>;
  onRemoveDictionary: (dictionary: DictionarySource) => Promise<void>;
}) {
  const { t } = useTranslation();

  return (
    <div className="settings-section settings-section-active learning-section" id="settings-panel-learning" role="tabpanel" aria-labelledby="settings-tab-learning">
      <div className="section-heading learning-page-heading">
        <div>
          <GraduationCap size={18} />
          <h2>{t("settings.learning.title")}</h2>
        </div>
      </div>
      <div className="learning-settings-list">
        <LearningAiSettingsSection settings={settings} />
        <section className="learning-settings-group card-template-settings-group" aria-labelledby="learning-card-templates-title">
          <div className="section-heading">
            <div>
              <CreditCard size={18} />
              <h3 id="learning-card-templates-title">{t("learning.card.templates.title")}</h3>
            </div>
          </div>
          <CardTemplateLayoutEditor />
        </section>
        <DictionarySettingsSection
          locale={locale}
          selectionLookupEnabled={selectionLookupEnabled}
          dictionaries={dictionaries}
          busy={dictionaryBusy}
          message={dictionaryMessage}
          messageError={dictionaryMessageError}
          progress={dictionaryProgress}
          fileInputRef={dictionaryFileRef}
          onSelectionLookupChange={onSelectionLookupChange}
          onChoose={onChooseDictionary}
          onRemove={onRemoveDictionary}
        />
      </div>
    </div>
  );
}

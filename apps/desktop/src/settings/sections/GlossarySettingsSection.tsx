import { BookOpenText } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { ApiProfileView } from "../../providers/types";
import type { Settings } from "../types";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { GlossaryEditor } from "../glossary/GlossaryEditor";
import type { ApplySettings } from "../settings-types";
import { PreferenceToggle } from "../SettingsControls";

const TRADITIONAL_MT_PROVIDERS = new Set(["deepl", "microsoft_translator"]);

function usesTraditionalMtTarget(draft: Settings, apiProfiles: ApiProfileView[]): boolean {
  if (!draft.glossary.llm_enabled) return false;
  const profilesById = new Map(apiProfiles.map((profile) => [profile.id, profile]));
  const targets = [...draft.translation.speaker_targets, ...draft.translation.microphone_targets];
  return targets.some((target) => {
    const backend = target.use_default_model ? draft.model_defaults.translation.backend : target.backend;
    if (backend !== "api") return false;
    const profileId = target.use_default_model ? draft.model_defaults.translation.profile_id : target.profile_id;
    const provider = profileId ? profilesById.get(profileId)?.provider : undefined;
    return provider !== undefined && TRADITIONAL_MT_PROVIDERS.has(provider);
  });
}

function configuredTargetLanguages(draft: Settings): string[] {
  const langs: string[] = [];
  const seen = new Set<string>();
  for (const target of [...draft.translation.speaker_targets, ...draft.translation.microphone_targets]) {
    const code = target.target_language.trim();
    if (code && !seen.has(code)) {
      seen.add(code);
      langs.push(code);
    }
  }
  return langs.length ? langs : ["zh-Hans"];
}

export function GlossarySettingsSection({
  draft,
  apiProfiles = [],
  applySettings,
  onClearSettingsError,
}: {
  draft: Settings;
  apiProfiles?: ApiProfileView[];
  applySettings: ApplySettings;
  onClearSettingsError?: () => void;
}) {
  const { t } = useTranslation();
  const updateGlossary = (patch: Partial<Settings["glossary"]>) => applySettings((current) => ({
    ...current,
    glossary: { ...current.glossary, ...patch },
  }));
  const showTraditionalMtNotice = usesTraditionalMtTarget(draft, apiProfiles);

  return (
    <div className="settings-section settings-section-active glossary-section" id="settings-panel-glossary" role="tabpanel" aria-labelledby="settings-tab-glossary">
      <div className="section-heading">
        <div>
          <BookOpenText size={18} />
          <h2>{t("settings.glossary.title")}</h2>
        </div>
      </div>

      <div className="settings-toggle-list glossary-usage-toggles">
        <PreferenceToggle
          title={t("settings.glossary.llmEnabled")}
          description={t("settings.glossary.llmEnabledDescription")}
          checked={draft.glossary.llm_enabled}
          disabled={false}
          onChange={(llm_enabled) => updateGlossary({ llm_enabled })}
        />
        <PreferenceToggle
          title={t("settings.glossary.asrEnabled")}
          description={t("settings.glossary.asrEnabledDescription")}
          checked={draft.glossary.asr_enabled}
          disabled={false}
          onChange={(asr_enabled) => updateGlossary({ asr_enabled })}
        />
      </div>

      {showTraditionalMtNotice && (
        <InlineAlert tone="warning" compact>
          {t("settings.glossary.traditionalMtNotice")}
        </InlineAlert>
      )}

      <GlossaryEditor
        sources={draft.glossary.sources}
        targetLanguages={configuredTargetLanguages(draft)}
        disabled={false}
        onClearSettingsError={onClearSettingsError}
        onChange={(sources, afterSave, afterError) => applySettings((current) => ({
          ...current,
          glossary: { ...current.glossary, sources },
        }), afterSave, afterError)}
      />
    </div>
  );
}

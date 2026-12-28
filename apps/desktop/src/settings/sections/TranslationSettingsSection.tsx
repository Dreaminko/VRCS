import { Languages, Workflow } from "lucide-react";
import { useTranslation } from "react-i18next";

import { liveTranslationServiceName } from "../../providers/recognition-services";
import { supportsContext, supportsLlmModels, supportsTranslation } from "../../providers/api-profile-purpose";
import type { ApiProfileView } from "../../providers/types";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import type {
  Settings,
  TranslationSettings,
} from "../types";
import type { ApplySettings } from "../settings-types";
import { DEFAULT_RUBY_SETTINGS } from "../../shared/protocol/ruby";
import { RubySettingsCard } from "../ruby/RubySettingsCard";
import { LanguagePresetSettings } from "../translation/LanguagePresetSettings";
import { TranslationEnhancementSettings } from "../translation/TranslationEnhancementSettings";
import { TranslationRouteList } from "../translation/TranslationRouteList";
import {
  liveTranslationOnlyNeedsModelForManualOrExtraTargets,
  translationModelIssue,
} from "../translation/translation-readiness";
import { translationModelSelection, translationPromptBackend } from "../model-selection";

export function TranslationSettingsSection({ draft, locale = "en-US", apiProfiles, applySettings, onOpenModelAssignments }: {
  draft: Settings;
  locale?: string;
  apiProfiles: ApiProfileView[];
  applySettings: ApplySettings;
  onOpenModelAssignments?: () => void;
}) {
  const { t } = useTranslation();
  const liveService = liveTranslationServiceName(draft.asr.backend);
  const liveTranslate = Boolean(liveService);
  const translationProfiles = apiProfiles.filter(supportsTranslation);
  const configuredTargets = [...draft.translation.speaker_targets, ...draft.translation.microphone_targets];
  const localConfigured = translationModelSelection(draft).backend === "plamo_local"
    || configuredTargets.some((target) => target.backend === "plamo_local");
  const translationUnavailable = !liveTranslate && !translationProfiles.length && !localConfigured;
  const modelIssue = translationModelIssue(draft, apiProfiles);
  const liveCoversSingleAuto = liveTranslationOnlyNeedsModelForManualOrExtraTargets(draft);
  const modeHintKey = translationUnavailable
    ? "settings.translation.noProfiles"
    : modelIssue === null
      ? null
      : liveCoversSingleAuto
        ? "settings.translation.liveTranslateModelOptionalHint"
        : modelIssue === "default_model_missing"
          ? "settings.translation.defaultModelMissing"
          : modelIssue === "profile_missing"
            ? "settings.translation.profileMissing"
            : modelIssue === "model_required"
              ? "settings.translation.modelRequired"
              : modelIssue === "profile_unavailable"
                ? "settings.translation.profileUnavailable"
                : null;
  const nativeFirstRoute = liveTranslate && draft.translation.mode === "automatic";
  const enhancementRoutes = [draft.translation.speaker_targets, draft.translation.microphone_targets]
    .flatMap((targets) => nativeFirstRoute ? targets.slice(1) : targets)
    .filter((target) => target.backend === "plamo_local"
      || translationProfiles.some((profile) => profile.id === target.profile_id && supportsLlmModels(profile) && supportsContext(profile)));
  const localContextOnly = enhancementRoutes.every((target) => {
    if (target.backend === "plamo_local") return true;
    const profile = translationProfiles.find((item) => item.id === target.profile_id);
    return profile?.is_local ?? profile?.capabilities.is_local ?? false;
  });
  const updateTranslation = (translation: TranslationSettings) => applySettings((current) => ({
    ...current,
    translation,
  }));
  const updateSettings = (settings: Settings) => applySettings(() => settings);

  return (
    <div className="settings-section settings-section-active translation-section" id="settings-panel-translation" role="tabpanel" aria-labelledby="settings-tab-translation">
      <div className="section-heading">
        <div>
          <Languages size={18} />
          <h2>{t("settings.translation.title")}</h2>
        </div>
      </div>

      <div className="translation-config">
        <div className="translation-config-row translation-mode-row">
          <div className="translation-config-title">
            <Workflow size={17} />
            <span><strong>{t("settings.translation.mode")}</strong></span>
          </div>
          <div className="field">
            <SegmentedToggleGroup className="translation-mode-options" aria-label={t("settings.translation.mode")}>
              {(["disabled", "manual", "automatic"] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  aria-pressed={draft.translation.mode === mode}
                  className={draft.translation.mode === mode ? "active" : ""}
                  disabled={translationUnavailable}
                  onClick={() => updateTranslation({ ...draft.translation, mode })}
                >
                  {t(`settings.translation.modes.${mode}`)}
                </button>
              ))}
            </SegmentedToggleGroup>
            {modeHintKey && (
              <div className="translation-mode-hint">
                <small>{t(modeHintKey)}</small>
                {!translationUnavailable && onOpenModelAssignments && (
                  <button
                    className="secondary-button translation-mode-hint-action"
                    type="button"
                    onClick={onOpenModelAssignments}
                  >
                    {t("settings.translation.goToModelAssignments")}
                  </button>
                )}
              </div>
            )}
          </div>
        </div>

        <div className="translation-config-row translation-routes-row">
          <div className="translation-config-title">
            <Languages size={17} />
            <span>
              <strong>{t("settings.translation.targetLanguageSettings")}</strong>
            </span>
          </div>
          <div className="translation-route-groups">
            {nativeFirstRoute && liveService && (
              <div className="translation-live-route-hint" role="note">
                <strong>{liveService}</strong>
                <small>{t("settings.translation.liveTranslateFirstTargetHint")}</small>
              </div>
            )}
            <TranslationRouteList
              modelSelection={translationModelSelection(draft)}
              title={t("settings.translation.targetLanguageForSelf")}
              targets={draft.translation.microphone_targets}
              liveService={liveTranslate && draft.translation.mode === "automatic" ? draft.asr.backend : undefined}
              profiles={translationProfiles}
              disabled={false}
              onChange={(microphone_targets) => updateTranslation({
                ...draft.translation,
                microphone_targets,
              })}
            />
            <TranslationRouteList
              modelSelection={translationModelSelection(draft)}
              title={t("settings.translation.targetLanguageForOtherParty")}
              targets={draft.translation.speaker_targets}
              liveService={liveTranslate && draft.translation.mode === "automatic" ? draft.asr.backend : undefined}
              profiles={translationProfiles}
              disabled={false}
              onChange={(speaker_targets) => updateTranslation({
                ...draft.translation,
                speaker_targets,
              })}
            />
            <LanguagePresetSettings
              settings={draft}
              disabled={false}
              onChange={updateSettings}
            />
          </div>
        </div>

        {enhancementRoutes.length > 0 && (
          <TranslationEnhancementSettings
            translation={draft.translation}
            preferredTarget={enhancementRoutes[0].target_language}
            backend={translationPromptBackend(enhancementRoutes)}
            localContextOnly={localContextOnly}
            disabled={false}
            onChange={(patch) => updateTranslation({
              ...draft.translation,
              prompt: { ...draft.translation.prompt, ...patch },
            })}
          />
        )}

        <RubySettingsCard
          ruby={draft.ruby}
          features={draft.features}
          locale={locale}
          onChange={(updater) =>
            applySettings((current) => ({
              ...current,
              ruby: updater(current.ruby ?? DEFAULT_RUBY_SETTINGS),
            }))}
        />
      </div>
    </div>
  );
}

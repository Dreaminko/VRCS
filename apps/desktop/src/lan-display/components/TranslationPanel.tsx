import { useTranslation } from "react-i18next";
import { Cpu, Languages, Loader2, Trash2, X } from "lucide-react";

import { DropdownField } from "../../shared/ui/DropdownField.tsx";
import type { DropdownOption } from "../../shared/ui/DropdownField.tsx";
import { langLabel, langSearchText } from "../helpers.ts";
import type {
  PendingTransDiscardAction,
  TranslationDraftState,
  TranslationMode,
  TranslationStateSnapshot,
  TranslationTargetConfig,
} from "../types.ts";

export interface TranslationPanelProps {
  translationState: TranslationStateSnapshot;
  draft: TranslationDraftState;
  busy: boolean;
  dirty: boolean;
  error: string;
  pendingDiscard: PendingTransDiscardAction | null;
  onClose: () => void;
  onSwitchSession: (mode: "global" | "preset", presetId?: string) => void;
  onUpdateDraft: (updater: (prev: TranslationDraftState) => TranslationDraftState) => void;
  onCommit: () => void;
  onConfirmDiscard: () => void;
  onCancelDiscard: () => void;
}

type TargetGroupKey = "speaker_targets" | "microphone_targets";

export function TranslationPanel({
  translationState,
  draft,
  busy,
  dirty,
  error,
  pendingDiscard,
  onClose,
  onSwitchSession,
  onUpdateDraft,
  onCommit,
  onConfirmDiscard,
  onCancelDiscard,
}: TranslationPanelProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en-US";

  const activeKind = translationState.language_session?.kind;
  const activePresetId =
    activeKind === "preset" ? translationState.language_session?.preset_id : null;
  const presets = Array.isArray(translationState.language_presets)
    ? translationState.language_presets
    : [];

  const allLangs = translationState.supported_translation_languages || [
    "zh-Hans",
    "en",
    "ja",
    "ko",
  ];
  const plamoLangs = translationState.plamo_supported_languages || allLangs;
  const profiles = translationState.translation_profiles || [];
  const plamoReady = Boolean(translationState.plamo_ready);

  const handleAddTarget = (group: TargetGroupKey) => {
    if (busy) return;
    onUpdateDraft((prev) => {
      const list = prev[group];
      if (list.length >= 3) return prev;
      const nextLang =
        allLangs.find((c) => !list.some((item) => item.target_language === c)) || "en";
      const nextTarget: TranslationTargetConfig = {
        target_language: nextLang,
        use_default_model: true,
        backend: "api",
        profile_id: null,
        model: "",
        thinking_enabled: false,
      };
      return {
        ...prev,
        [group]: [...list, nextTarget],
      };
    });
  };

  const handleRemoveTarget = (group: TargetGroupKey, idx: number) => {
    if (busy) return;
    onUpdateDraft((prev) => {
      const list = prev[group];
      if (list.length <= 1) return prev;
      return {
        ...prev,
        [group]: list.filter((_, i) => i !== idx),
      };
    });
  };

  const handleChangeTargetLang = (group: TargetGroupKey, idx: number, lang: string) => {
    if (busy) return;
    onUpdateDraft((prev) => ({
      ...prev,
      [group]: prev[group].map((item, i) =>
        i === idx ? { ...item, target_language: lang } : item,
      ),
    }));
  };

  const handleChangeTargetRoute = (group: TargetGroupKey, idx: number, val: string) => {
    if (busy) return;
    onUpdateDraft((prev) => ({
      ...prev,
      [group]: prev[group].map((entry, i) => {
        if (i !== idx) return entry;
        if (val === "__default__") {
          return { ...entry, use_default_model: true };
        }
        if (val === "__plamo__") {
          const nextLang =
            plamoLangs.length && !plamoLangs.includes(entry.target_language)
              ? plamoLangs[0]
              : entry.target_language;
          return {
            ...entry,
            use_default_model: false,
            backend: "plamo_local",
            profile_id: null,
            model:
              translationState.plamo_model_id || "plamo-3-translate-0.8b-q4_k_m",
            thinking_enabled: false,
            reasoning_control: null,
            target_language: nextLang,
          };
        }
        if (val.startsWith("profile:")) {
          const profId = val.slice("profile:".length);
          const prof = profiles.find((p) => p.id === profId);
          const nextLang =
            prof &&
            Array.isArray(prof.supported_languages) &&
            prof.supported_languages.length &&
            !prof.supported_languages.includes(entry.target_language)
              ? prof.supported_languages[0]
              : entry.target_language;
          return {
            ...entry,
            use_default_model: false,
            backend: "api",
            profile_id: profId,
            model:
              (entry.model_by_profile && entry.model_by_profile[profId]) ||
              prof?.default_model ||
              "",
            target_language: nextLang,
          };
        }
        return entry;
      }),
    }));
  };

  const handleChangeTargetModel = (group: TargetGroupKey, idx: number, model: string) => {
    if (busy) return;
    onUpdateDraft((prev) => ({
      ...prev,
      [group]: prev[group].map((entry, i) => {
        if (i !== idx) return entry;
        const nextMap = entry.profile_id
          ? { ...(entry.model_by_profile || {}), [entry.profile_id]: model }
          : entry.model_by_profile;
        return {
          ...entry,
          model,
          model_by_profile: nextMap,
        };
      }),
    }));
  };

  const renderTargetRows = (groupKey: TargetGroupKey, targets: TranslationTargetConfig[]) =>
    targets.map((target, idx) => {
      const isPlamo = !target.use_default_model && target.backend === "plamo_local";
      const activeProf =
        !target.use_default_model && target.backend === "api" && target.profile_id
          ? profiles.find((p) => p.id === target.profile_id) || null
          : null;
      const profLangs =
        activeProf &&
        Array.isArray(activeProf.supported_languages) &&
        activeProf.supported_languages.length
          ? activeProf.supported_languages
          : allLangs;
      const allowedLangs = isPlamo ? plamoLangs : profLangs;
      const routeValue = target.use_default_model
        ? "__default__"
        : target.backend === "plamo_local"
          ? "__plamo__"
          : `profile:${target.profile_id || ""}`;
      const showModelInput = Boolean(activeProf && activeProf.requires_model);

      const langOptions: DropdownOption[] = allowedLangs.map((code) => ({
        value: code,
        label: langLabel(code, locale),
        searchText: langSearchText(code, locale),
      }));
      const routeOptions: DropdownOption[] = [
        { value: "__default__", label: t("lanDisplay.defaultRoute") },
        ...(plamoReady || isPlamo
          ? [{ value: "__plamo__", label: t("lanDisplay.plamoLocal") }]
          : []),
        ...profiles.map((p) => ({
          value: `profile:${p.id}`,
          label: p.name,
          description: p.default_model || "",
        })),
      ];

      return (
        <div key={`${groupKey}-${idx}`} className="target-row">
          <div className="target-row-head">
            <DropdownField
              label={
                groupKey === "speaker_targets"
                  ? t("lanDisplay.speakerTargets")
                  : t("lanDisplay.micTargets")
              }
              value={target.target_language}
              options={langOptions}
              disabled={busy}
              icon={<Languages size={14} />}
              floating
              floatingLayer="dialog"
              searchable={langOptions.length > 8}
              searchPlaceholder={t("lanDisplay.searchPlaceholder")}
              emptyLabel={t("lanDisplay.searchEmpty")}
              onChange={(val) => handleChangeTargetLang(groupKey, idx, val)}
            />
            {targets.length > 1 && (
              <button
                type="button"
                className="target-remove-btn"
                disabled={busy}
                data-action="remove-target"
                data-group={groupKey}
                data-idx={idx}
                aria-label={t("lanDisplay.removeTarget")}
                title={t("lanDisplay.removeTarget")}
                onClick={() => handleRemoveTarget(groupKey, idx)}
              >
                <Trash2 size={15} aria-hidden="true" />
              </button>
            )}
          </div>
          <div className="target-row-controls">
            <DropdownField
              label={t("lanDisplay.defaultRoute")}
              value={routeValue}
              options={routeOptions}
              disabled={busy}
              icon={<Cpu size={14} />}
              floating
              floatingLayer="dialog"
              searchable={routeOptions.length > 8}
              searchPlaceholder={t("lanDisplay.searchPlaceholder")}
              emptyLabel={t("lanDisplay.searchEmpty")}
              onChange={(val) => handleChangeTargetRoute(groupKey, idx, val)}
            />
            {showModelInput && (
              <input
                type="text"
                className="text-input"
                disabled={busy}
                placeholder={t("lanDisplay.modelInputPlaceholder")}
                value={target.model || ""}
                onChange={(e) => handleChangeTargetModel(groupKey, idx, e.target.value)}
              />
            )}
          </div>
        </div>
      );
    });

  const transModes: Array<{ val: TranslationMode; label: string }> = [
    { val: "automatic", label: t("lanDisplay.tModeAuto") },
    { val: "manual", label: t("lanDisplay.tModeManual") },
    { val: "disabled", label: t("lanDisplay.tModeOff") },
  ];

  const commitLabel = busy
    ? t("lanDisplay.applying")
    : draft.new_preset_name.trim()
      ? `${t("lanDisplay.applySettings")} + ${t("lanDisplay.savePresetBtn")}`
      : t("lanDisplay.applySettings");

  return (
    <div
      className="sheet-scrim"
      data-action="scrim-close"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <section
        className="sheet-panel"
        role="dialog"
        aria-modal="true"
        aria-label={t("lanDisplay.transDrawerTitle")}
      >
        <header className="sheet-header">
          <div className="sheet-header-title">
            <h2>{t("lanDisplay.transDrawerTitle")}</h2>
            {dirty && (
              <span className="unsaved-badge" data-testid="trans-unsaved-badge">
                {t("lanDisplay.unsavedChanges")}
              </span>
            )}
          </div>
          <button
            type="button"
            className="icon-btn"
            data-action="close-panel"
            onClick={onClose}
          >
            <X aria-hidden="true" />
          </button>
        </header>

        {pendingDiscard && (
          <div
            className="alert-banner warning unsaved-confirm-banner"
            role="alert"
            data-testid="trans-unsaved-confirm"
          >
            <span>
              {pendingDiscard.kind === "switch"
                ? t("lanDisplay.unsavedConfirmSwitch")
                : t("lanDisplay.unsavedConfirmClose")}
            </span>
            <div className="unsaved-confirm-actions">
              <button
                type="button"
                className="secondary-btn compact"
                data-action="cancel-discard"
                onClick={onCancelDiscard}
              >
                {t("lanDisplay.keepEditingBtn")}
              </button>
              <button
                type="button"
                className="primary-btn compact"
                data-action="confirm-discard"
                disabled={busy}
                onClick={onConfirmDiscard}
              >
                {t("lanDisplay.discardChangesBtn")}
              </button>
            </div>
          </div>
        )}

        <div className="sheet-body" id="trans-panel-body">
          {error && <div className="alert-banner error">{error}</div>}

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.presetsTitle")}</span>
            <div className="preset-list">
              <button
                type="button"
                className={`preset-item${activeKind === "global" ? " active" : ""}`}
                disabled={busy}
                data-action="switch-session"
                data-mode="global"
                onClick={() => onSwitchSession("global")}
              >
                <div>
                  <strong>{t("lanDisplay.globalPreset")}</strong>
                </div>
              </button>
              {presets.map((p) => {
                const spkSummary = (p.speaker_targets || [])
                  .map((x) => langLabel(x.target_language, locale))
                  .join(", ");
                const micSummary = (p.microphone_targets || [])
                  .map((x) => langLabel(x.target_language, locale))
                  .join(", ");
                return (
                  <button
                    key={p.id}
                    type="button"
                    className={`preset-item${activePresetId === p.id ? " active" : ""}`}
                    disabled={busy}
                    data-action="switch-session"
                    data-mode="preset"
                    data-id={p.id}
                    onClick={() => onSwitchSession("preset", p.id)}
                  >
                    <div>
                      <strong>{p.name}</strong>
                      <small>
                        {t("lanDisplay.srcSpeaker")}: → {spkSummary || "-"} ·{" "}
                        {t("lanDisplay.srcMic")}: → {micSummary || "-"}
                      </small>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.translationMode")}</span>
            <div className="segmented">
              {transModes.map((m) => (
                <button
                  key={m.val}
                  type="button"
                  className={draft.translation_mode === m.val ? "active" : ""}
                  disabled={busy}
                  data-action="set-trans-mode"
                  data-val={m.val}
                  onClick={() => {
                    if (busy) return;
                    onUpdateDraft((prev) => ({ ...prev, translation_mode: m.val }));
                  }}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.speakerTargets")}</span>
            {renderTargetRows("speaker_targets", draft.speaker_targets)}
            {draft.speaker_targets.length < 3 && (
              <button
                type="button"
                className="secondary-btn compact"
                disabled={busy}
                data-action="add-target"
                data-group="speaker_targets"
                onClick={() => handleAddTarget("speaker_targets")}
              >
                {t("lanDisplay.addTarget")}
              </button>
            )}
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.micTargets")}</span>
            {renderTargetRows("microphone_targets", draft.microphone_targets)}
            {draft.microphone_targets.length < 3 && (
              <button
                type="button"
                className="secondary-btn compact"
                disabled={busy}
                data-action="add-target"
                data-group="microphone_targets"
                onClick={() => handleAddTarget("microphone_targets")}
              >
                {t("lanDisplay.addTarget")}
              </button>
            )}
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.oscQuickTitle")}</span>
            <div className="row-between">
              <div className="row-label">
                <strong>{t("lanDisplay.oscEnable")}</strong>
              </div>
              <button
                type="button"
                className="switch-btn"
                role="switch"
                disabled={busy}
                aria-checked={draft.osc_enabled}
                onClick={() => {
                  if (busy) return;
                  onUpdateDraft((prev) => ({ ...prev, osc_enabled: !prev.osc_enabled }));
                }}
              >
                <span />
              </button>
            </div>
            <div className="row-between">
              <div className="row-label">
                <strong>{t("lanDisplay.oscPreserveOrig")}</strong>
              </div>
              <button
                type="button"
                className="switch-btn"
                role="switch"
                disabled={busy}
                aria-checked={draft.osc_preserve_original}
                onClick={() => {
                  if (busy) return;
                  onUpdateDraft((prev) => ({
                    ...prev,
                    osc_preserve_original: !prev.osc_preserve_original,
                  }));
                }}
              >
                <span />
              </button>
            </div>
            {translationState.unitext?.feature_enabled && (
              <div className="row-between">
                <div className="row-label">
                  <strong>{t("lanDisplay.unitextEnable")}</strong>
                </div>
                <button
                  type="button"
                  className="switch-btn"
                  role="switch"
                  disabled={busy}
                  aria-checked={draft.unitext_enabled}
                  onClick={() => {
                    if (busy) return;
                    onUpdateDraft((prev) => ({
                      ...prev,
                      unitext_enabled: !prev.unitext_enabled,
                    }));
                  }}
                >
                  <span />
                </button>
              </div>
            )}
          </div>

          <div className="setting-card">
            <input
              type="text"
              className="text-input"
              id="new-preset-input"
              maxLength={40}
              disabled={busy}
              placeholder={t("lanDisplay.savePresetPlaceholder")}
              value={draft.new_preset_name}
              onChange={(e) => {
                if (busy) return;
                onUpdateDraft((prev) => ({ ...prev, new_preset_name: e.target.value }));
              }}
            />
            <button
              type="button"
              className="primary-btn"
              id="commit-trans-btn"
              disabled={busy}
              data-action="commit-trans-settings"
              onClick={onCommit}
            >
              {busy && <Loader2 className="spinning" aria-hidden="true" />}
              <span>{commitLabel}</span>
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}

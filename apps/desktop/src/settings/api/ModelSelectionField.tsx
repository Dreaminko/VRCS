import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Cloud, Cpu, Pencil, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";

import { profileSupportsCapability } from "../../providers/provider-catalog";
import { LocalModelIconBadge, ProviderIconBadge } from "../../providers/ProviderIconBadge";
import type { ApiCapability, ApiProfileView } from "../../providers/types";
import { DropdownField, EditableDropdownField } from "../../shared/ui/DropdownField";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import {
  switchTranslationBackend,
  switchTranslationProfile,
  selectTranslationModel,
  translationModels,
  updateTranslationModel,
} from "../../translation/translation-model-selection";
import { normalizeReasoningControlForModel } from "../../translation/translation-thinking";
import type { ReasoningSetting } from "../../translation/translation-thinking";
import { SettingsDialog } from "../../shared/ui/SettingsDialog";
import { useProfileModels } from "../hooks/useProfileModels";
import {
  isLocalLlamaProfile,
  localLlamaModelsForCapability,
  MANAGED_LLAMA_PROFILE_ID,
  useLocalLlamaModels,
  type CustomLocalModelView,
} from "../local-llama-api";
import {
  defaultBindingNeedsModel,
  isModelSelectionDirty,
  profileDropdownOption,
  resolveModelSelection,
} from "../model-selection";
import { ReasoningControlField } from "../ReasoningControlField";
import type { ModelBinding, ModelSelection, TranslationTargetSettings } from "../types";
import { selectVisionModel, visionModels } from "../vision-settings";
import { CapabilityNotice, usePlatformCapabilities } from "../../core-client/capabilities";

const PLAMO_LOCAL_OPTION_VALUE = "__plamo_local__";

export interface ModelChoice extends ModelSelection {
  thinking_enabled?: boolean;
  reasoning_control?: ReasoningSetting | null;
}

function isLocalBinding(
  capability: ApiCapability,
  value: Pick<ModelBinding, "backend" | "profile_id">,
): boolean {
  if (capability === "text_translation" && value.backend === "plamo_local") {
    return true;
  }
  return (value.backend ?? "api") === "api" && value.profile_id === MANAGED_LLAMA_PROFILE_ID;
}

export function modelBindingLabel(
  value: ModelBinding,
  profiles: ApiProfileView[],
  empty: string,
  localModels: CustomLocalModelView[] = [],
): string {
  if (value.backend === "plamo_local") return "PLaMo 3 Translate 0.8B";
  if (!value.profile_id) return empty;
  const profile = profiles.find((item) => item.id === value.profile_id);
  const modelLabel = value.profile_id === MANAGED_LLAMA_PROFILE_ID
    ? (localModels.find((item) => item.id === value.model)?.name ?? value.model)
    : value.model;
  const profileLabel = profile?.name ?? (
    value.profile_id === MANAGED_LLAMA_PROFILE_ID ? "Local llama.cpp" : value.profile_id
  );
  return [profileLabel, modelLabel].filter(Boolean).join(" / ");
}

export function ModelSourceToggle({ useDefaultModel, label, onChange }: {
  useDefaultModel: boolean;
  label: string;
  onChange: (useDefaultModel: boolean) => void;
}) {
  const { t } = useTranslation();
  return <SegmentedToggleGroup className="model-source-toggle" aria-label={label}>
    {([
      [true, t("settings.modelAssignments.followingDefault")],
      [false, t("settings.modelAssignments.independent")],
    ] as const).map(([value, text]) => <button key={String(value)} type="button"
      aria-pressed={useDefaultModel === value} className={useDefaultModel === value ? "active" : ""}
      onClick={() => onChange(value)}>{text}</button>)}
  </SegmentedToggleGroup>;
}

function ModelBackendToggle({
  capability,
  value,
  profiles,
  localModels,
  disabled = false,
  iconOnly = false,
  onChange,
}: {
  capability: ApiCapability;
  value: ModelChoice;
  profiles: ApiProfileView[];
  localModels: CustomLocalModelView[];
  disabled?: boolean;
  iconOnly?: boolean;
  onChange: (value: ModelChoice) => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const isLocal = isLocalBinding(capability, value);
  const cloudBinding = useRef<ModelBinding | null>(
    !isLocal ? { backend: "api", profile_id: value.profile_id, model: value.model } : null,
  );
  const localBinding = useRef<ModelBinding | null>(
    isLocal ? { backend: value.backend ?? "api", profile_id: value.profile_id, model: value.model } : null,
  );
  const cloudProfiles = profiles.filter(
    (profile) => profileSupportsCapability(profile, capability) && !isLocalLlamaProfile(profile),
  );
  const eligibleLocal = localLlamaModelsForCapability(localModels, capability);
  const localSupported = capability === "text_translation"
    ? Boolean(core?.inference.local_translation.supported || core?.inference.local_llama.supported)
    : Boolean(core?.inference.local_llama.supported);
  const localUnavailableTitle = !localSupported
    ? t(
      capability === "text_translation"
        ? "platform.local_translation_unavailable"
        : "platform.local_llama_unavailable",
    )
    : undefined;

  return <SegmentedToggleGroup className={`translation-backend-toggle${iconOnly ? " icon-only" : ""}`}
    aria-label={t("settings.translation.backend")}>
    {(["cloud", "local"] as const).map((mode) => {
      const active = (mode === "local") === isLocal;
      const label = t(`settings.modelAssignments.backends.${mode}`);
      return <button key={mode} type="button" aria-label={label}
        aria-pressed={active}
        className={active ? "active" : ""}
        disabled={disabled || (mode === "local" && !localSupported)}
        title={mode === "local" ? localUnavailableTitle : undefined}
        data-tooltip={iconOnly ? label : undefined}
        onClick={() => {
          if (active) return;
          if (mode === "local") {
            cloudBinding.current = {
              backend: "api",
              profile_id: value.profile_id,
              model: value.model,
            };
            const remembered = localBinding.current;
            const rememberedValid = remembered && (
              (capability === "text_translation" && remembered.backend === "plamo_local")
              || (Boolean(remembered.model.trim()) && eligibleLocal.some((item) => item.id === remembered.model))
            );
            if (rememberedValid) {
              if (capability === "text_translation" && remembered.backend === "plamo_local") {
                onChange(switchTranslationBackend(value, "plamo_local"));
              } else {
                onChange({
                  ...value,
                  ...remembered,
                  backend: "api",
                  ...("thinking_enabled" in value ? { reasoning_control: null } : {}),
                });
              }
              return;
            }
            if (capability === "text_translation" && core?.inference.local_translation.supported) {
              onChange(switchTranslationBackend(value, "plamo_local"));
              return;
            }
            onChange({
              ...value,
              backend: "api",
              profile_id: MANAGED_LLAMA_PROFILE_ID,
              model: eligibleLocal[0]?.id ?? "",
              ...("thinking_enabled" in value ? { reasoning_control: null } : {}),
            });
          } else {
            localBinding.current = {
              backend: value.backend ?? "api",
              profile_id: value.profile_id,
              model: value.model,
            };
            const remembered = cloudBinding.current;
            const rememberedValid = remembered && Boolean(
              remembered.profile_id && cloudProfiles.some((profile) => profile.id === remembered.profile_id),
            );
            onChange({
              ...value,
              ...(rememberedValid ? remembered : {
                backend: "api",
                profile_id: cloudProfiles[0]?.id ?? null,
                model: "",
              }),
              backend: "api",
              ...("thinking_enabled" in value ? { reasoning_control: null } : {}),
            });
          }
        }}>
        {iconOnly ? (mode === "cloud" ? <Cloud size={14} /> : <Cpu size={14} />) : label}
      </button>;
    })}
  </SegmentedToggleGroup>;
}

export function DefaultModelEditor({ title, icon, value, profiles, capability, onChange, onPendingChange }: {
  title: string;
  icon?: ReactNode;
  value: ModelBinding;
  profiles: ApiProfileView[];
  capability: ApiCapability;
  onChange: (value: ModelBinding) => void;
  onPendingChange?: (pending: boolean) => void;
}) {
  const { t } = useTranslation();
  const localCatalog = useLocalLlamaModels();
  const [pending, setPending] = useState<{ binding: ModelBinding; autoSelect: boolean } | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const prevValueRef = useRef({
    backend: value.backend ?? "api",
    profile_id: value.profile_id ?? null,
    model: value.model,
  });
  const onPendingChangeRef = useRef(onPendingChange);
  onPendingChangeRef.current = onPendingChange;

  useEffect(() => {
    const nextBackend = value.backend ?? "api";
    const nextProfileId = value.profile_id ?? null;
    const prev = prevValueRef.current;
    if (
      prev.backend !== nextBackend
      || prev.profile_id !== nextProfileId
      || prev.model !== value.model
    ) {
      prevValueRef.current = {
        backend: nextBackend,
        profile_id: nextProfileId,
        model: value.model,
      };
      setPending(null);
    }
  }, [value.backend, value.profile_id, value.model]);

  useEffect(() => {
    if (!pending) return;
    if (isLocalBinding(capability, pending.binding) || !pending.binding.profile_id) return;
    const stillValid = profiles.some(
      (profile) => profile.id === pending.binding.profile_id && profileSupportsCapability(profile, capability),
    );
    if (!stillValid) {
      setPending(null);
    }
  }, [capability, pending, profiles]);

  const isPending = pending !== null;
  useLayoutEffect(() => {
    onPendingChangeRef.current?.(isPending);
  }, [isPending]);
  useLayoutEffect(() => () => {
    onPendingChangeRef.current?.(false);
  }, []);

  const displayed = pending?.binding ?? value;
  const apply = (next: ModelChoice, fromModeSwitch = false) => {
    const binding = {
      backend: next.backend ?? "api",
      profile_id: next.profile_id,
      model: next.model.trim(),
    } satisfies ModelBinding;
    if (
      defaultBindingNeedsModel(capability, binding, profiles)
      || (fromModeSwitch && !isLocalBinding(capability, binding) && !binding.profile_id)
    ) {
      const autoSelect = (
        capability === "text_translation"
        || capability === "text_generation"
        || capability === "image_understanding"
      )
        && !isLocalBinding(capability, binding)
        && (binding.profile_id !== displayed.profile_id
          || binding.backend !== (displayed.backend ?? "api"));
      setPending({ binding, autoSelect });
      return;
    }
    setPending(null);
    onChange(binding);
  };
  const showPendingAlert = Boolean(pending && !(pending.autoSelect && catalogLoading));
  return <section className="system-settings-group model-default-card">
    <div className="section-heading model-default-heading">
      <div>{icon}<h3>{title}</h3>
        <ModelBackendToggle
          iconOnly
          capability={capability}
          value={displayed}
          profiles={profiles}
          localModels={localCatalog.models}
          onChange={(next) => apply(next, true)}
        />
      </div>
    </div>
    <ModelBindingEditor
      value={displayed}
      profiles={profiles}
      localModels={localCatalog.models}
      localLoading={localCatalog.loading}
      capability={capability}
      autoSelectModel={Boolean(pending?.autoSelect)}
      onCatalogLoadingChange={setCatalogLoading}
      hideBackend
      onChange={(next) => apply(next, false)}
    />
    {showPendingAlert && (
      <InlineAlert
        tone="warning"
        compact
        role="status"
        className="model-default-pending-alert"
        actionLabel={t("settings.modelAssignments.revertPending")}
        onAction={() => setPending(null)}
      >
        {t("settings.modelAssignments.pendingUnsaved")}
      </InlineAlert>
    )}
  </section>;
}

export function ModelBindingEditor({
  value,
  profiles,
  localModels: localModelsProp,
  localLoading: localLoadingProp,
  capability,
  disabled = false,
  hideBinding = false,
  hideBackend = false,
  autoSelectModel = false,
  onCatalogLoadingChange,
  floatingLayer = "page",
  onChange,
}: {
  value: ModelChoice;
  profiles: ApiProfileView[];
  localModels?: CustomLocalModelView[];
  localLoading?: boolean;
  capability: ApiCapability;
  disabled?: boolean;
  hideBinding?: boolean;
  hideBackend?: boolean;
  autoSelectModel?: boolean;
  onCatalogLoadingChange?: (loading: boolean) => void;
  floatingLayer?: "page" | "dialog";
  onChange: (value: ModelChoice) => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const ownLocalCatalog = useLocalLlamaModels(localModelsProp === undefined);
  const localModels = localModelsProp ?? ownLocalCatalog.models;
  const localLoading = localLoadingProp ?? ownLocalCatalog.loading;

  const local = isLocalBinding(capability, value);
  const plamoLocal = capability === "text_translation" && value.backend === "plamo_local";
  const localLlamaSelected = local && !plamoLocal;

  const compatible = profiles.filter((profile) => profileSupportsCapability(profile, capability));
  const cloudProfiles = compatible.filter((profile) => !isLocalLlamaProfile(profile));
  const localLlamaProfile = compatible.find((profile) => isLocalLlamaProfile(profile));
  const eligibleLocal = localLlamaModelsForCapability(localModels, capability);
  const selectedLocalModel = localLlamaSelected
    ? localModels.find((item) => item.id === value.model)
    : undefined;
  const selected = !local
    ? cloudProfiles.find((profile) => profile.id === value.profile_id)
    : localLlamaSelected
      ? localLlamaProfile
      : undefined;
  const usesCloudModels = !local
    && (capability !== "text_translation" || Boolean(selected?.capabilities.supports_model_listing));
  const catalog = useProfileModels(selected, (usesCloudModels || localLlamaSelected) && !disabled);
  const models = capability === "image_understanding"
    ? visionModels(selected?.provider, { models: catalog.models, model_details: catalog.modelDetails })
    : translationModels(catalog.models, catalog.modelDetails);
  const unavailable = !local && Boolean(value.profile_id && !selected);
  const missingLocalModelFile = Boolean(
    localLlamaSelected && !localLoading && selectedLocalModel && selectedLocalModel.status === "missing",
  );
  const missingLocalRegistryEntry = Boolean(
    localLlamaSelected && !localLoading && value.model && !selectedLocalModel,
  );

  const onCatalogLoadingChangeRef = useRef(onCatalogLoadingChange);
  onCatalogLoadingChangeRef.current = onCatalogLoadingChange;

  useEffect(() => {
    onCatalogLoadingChangeRef.current?.(catalog.loading);
  }, [catalog.loading]);

  useEffect(() => () => {
    onCatalogLoadingChangeRef.current?.(false);
  }, []);

  useEffect(() => {
    if (!autoSelectModel || local || !selected?.capabilities.supports_model_listing
      || value.model.trim() || catalog.loading || catalog.error || !models.length) return;
    const model = capability === "image_understanding"
      ? selectVisionModel(models, catalog.modelDetails)
      : selectTranslationModel(selected.provider, models, "", catalog.modelDetails);
    if (model) onChange({ ...value, model });
  }, [
    autoSelectModel,
    capability,
    catalog.error,
    catalog.loading,
    catalog.modelDetails,
    local,
    models,
    onChange,
    selected,
    value,
  ]);

  const localOptions = capability === "text_translation"
    ? [
        {
          value: PLAMO_LOCAL_OPTION_VALUE,
          label: "PLaMo 3 Translate 0.8B",
          description: "PLaMo · CPU",
          icon: <LocalModelIconBadge name="PLaMo 3 Translate 0.8B" protocol="plamo_pfml3" />,
          disabled: !core?.inference.local_translation.supported,
        },
        ...eligibleLocal.map((item) => ({
          value: item.id,
          label: item.name,
          description: [
            item.metadata.quantization,
            "llama.cpp",
            item.status === "missing" ? t("settings.localLlama.missingBadge") : null,
          ].filter(Boolean).join(" · "),
          icon: (
            <LocalModelIconBadge
              name={item.name}
              architecture={item.metadata.architecture}
              protocol={item.effective_translation_protocol ?? item.metadata.detected_translation_protocol}
            />
          ),
        })),
        ...(!plamoLocal && value.model && !eligibleLocal.some((item) => item.id === value.model)
          ? [{
              value: value.model,
              label: value.model,
              description: t("settings.modelAssignments.unavailable"),
              icon: <LocalModelIconBadge name={value.model} />,
            }]
          : []),
      ]
    : [
        { value: "", label: t("settings.modelAssignments.selectLocalModel") },
        ...eligibleLocal.map((item) => ({
          value: item.id,
          label: item.name,
          description: [
            item.metadata.architecture,
            item.metadata.quantization,
            item.status === "missing" ? t("settings.localLlama.missingBadge") : "llama.cpp",
          ].filter(Boolean).join(" · "),
          icon: (
            <LocalModelIconBadge
              name={item.name}
              architecture={item.metadata.architecture}
              protocol={item.effective_translation_protocol ?? item.metadata.detected_translation_protocol}
            />
          ),
        })),
        ...(value.model && !eligibleLocal.some((item) => item.id === value.model)
          ? [{
              value: value.model,
              label: value.model,
              description: t("settings.modelAssignments.unavailable"),
              icon: <LocalModelIconBadge name={value.model} />,
            }]
          : []),
      ];

  return <div className="model-binding-editor" data-backend={local ? "local" : "api"}>
    {!hideBinding && !hideBackend && <div className="field model-backend-field">
      <span>{t("settings.translation.backend")}</span>
      <ModelBackendToggle
        iconOnly
        capability={capability}
        value={value}
        profiles={profiles}
        localModels={localModels}
        disabled={disabled}
        onChange={onChange}
      />
    </div>}

    {local && !hideBinding && <div className="field">
      <span>{t("settings.modelAssignments.localModel")}</span>
      <DropdownField
        label={t("settings.modelAssignments.localModel")}
        value={plamoLocal ? PLAMO_LOCAL_OPTION_VALUE : value.model}
        floating
        floatingLayer={floatingLayer}
        disabled={disabled}
        options={localOptions}
        onChange={(selectedValue) => {
          if (capability === "text_translation" && selectedValue === PLAMO_LOCAL_OPTION_VALUE) {
            onChange(switchTranslationBackend(value, "plamo_local"));
            return;
          }
          onChange({
            ...value,
            backend: "api",
            profile_id: MANAGED_LLAMA_PROFILE_ID,
            model: selectedValue,
            ...("thinking_enabled" in value ? { reasoning_control: null } : {}),
          });
        }}
      />
    </div>}

    {local && (
      <CapabilityNotice
        capability={plamoLocal ? core?.inference.local_translation : core?.inference.local_llama}
      />
    )}

    {localLlamaSelected && !localLoading && eligibleLocal.length === 0 && (
      <small>
        {t(
          capability === "image_understanding"
            ? "settings.modelAssignments.noLocalVisionModels"
            : "settings.modelAssignments.noLocalModels",
        )}
      </small>
    )}

    {missingLocalRegistryEntry && (
      <InlineAlert tone="warning" compact role="status" className="api-model-catalog-error">
        {t("settings.modelAssignments.unavailable")}
      </InlineAlert>
    )}

    {missingLocalModelFile && (
      <InlineAlert tone="warning" compact role="status" className="api-model-catalog-error">
        {t("settings.localLlama.missingBadge")}
      </InlineAlert>
    )}

    {!local && !hideBinding && (() => {
      const unavailableProfile = unavailable
        ? profiles.find((item) => item.id === value.profile_id)
        : undefined;
      return <div className="field">
        <span>{t("settings.translation.profile")}</span>
        <DropdownField label={t("settings.translation.profile")} value={value.profile_id ?? ""}
          floating floatingLayer={floatingLayer} searchable disabled={disabled}
          searchPlaceholder={t("settings.modelAssignments.profileSearchPlaceholder")}
          emptyLabel={t("settings.modelAssignments.profileEmpty")}
          options={[
            { value: "", label: t("settings.modelAssignments.selectProfile") },
            ...cloudProfiles.map((profile) => ({
              ...profileDropdownOption(profile),
              icon: <ProviderIconBadge provider={profile.provider} label={profile.provider_display_name || profile.name} />,
            })),
            ...(unavailable ? [{
              value: value.profile_id!,
              label: modelBindingLabel(value, profiles, "", localModels),
              description: t("settings.modelAssignments.unavailable"),
              icon: unavailableProfile
                ? <ProviderIconBadge provider={unavailableProfile.provider} label={unavailableProfile.provider_display_name || unavailableProfile.name} />
                : undefined,
            }] : []),
          ]}
          onChange={(profile_id) => {
            const next = cloudProfiles.find((profile) => profile.id === profile_id);
            onChange("target_language" in value && next
              ? { ...switchTranslationProfile(value as TranslationTargetSettings, next), reasoning_control: null }
              : { ...value, profile_id: profile_id || null, model: "",
                ...("thinking_enabled" in value ? { reasoning_control: null } : {}) });
          }} />
      </div>;
    })()}
    {!local && !hideBinding && usesCloudModels && <div className="field">
      <span>{t("settings.translation.model")}</span>
      <div className="translation-model-input-row">
        <EditableDropdownField label={t("settings.translation.model")} value={value.model}
          floating floatingLayer={floatingLayer} commitOnBlur disabled={disabled || !selected}
          placeholder={t("settings.translation.manualModel")}
          optionsDisabled={catalog.loading}
          options={models.map((model) => ({ value: model, label: model }))}
          onChange={(model) => onChange({ ...("target_language" in value
            ? updateTranslationModel(value as TranslationTargetSettings, model.trim()) : { ...value, model: model.trim() }),
            ...("thinking_enabled" in value ? { reasoning_control: normalizeReasoningControlForModel(
              selected?.provider, model.trim(), value.reasoning_control, catalog.modelDetails[model.trim()],
            ) } : {}) })} />
        <button className="api-row-icon-button" type="button"
          aria-label={t("settings.apiManagement.refreshModels")} data-tooltip={t("settings.apiManagement.refreshModels")}
          disabled={disabled || !selected || catalog.loading} onClick={() => void catalog.refresh()}>
          <RefreshCw size={15} className={catalog.loading ? "spin" : undefined} />
        </button>
      </div>
    </div>}
    {!local && unavailable && (
      <InlineAlert tone="warning" compact role="status" className="api-model-catalog-error">
        {t("settings.modelAssignments.unavailable")}
      </InlineAlert>
    )}
    {!local && selected && selected.capabilities.requires_api_key && !selected.credential.configured && (
      <InlineAlert tone="error" compact className="api-model-catalog-error">
        {t("settings.apiManagement.validation.apiKey")}
      </InlineAlert>
    )}
    {!local && catalog.error && (
      <InlineAlert tone="error" compact className="api-model-catalog-error">
        {catalog.error}
      </InlineAlert>
    )}
    {!local && usesCloudModels && selected && !catalog.loading && !catalog.error && !models.length
      && <small>{t("settings.apiManagement.modelsUnavailable")}</small>}
    {(!local || (localLlamaSelected && selected)) && "thinking_enabled" in value && (
      <ReasoningControlField
        provider={selected?.provider}
        model={value.model}
        details={catalog.modelDetails[value.model]}
        thinkingEnabled={value.thinking_enabled ?? false}
        value={value.reasoning_control}
        disabled={disabled || !selected}
        floatingLayer={floatingLayer}
        onChange={(patch) => onChange({ ...value, ...patch })}
      />
    )}
  </div>;
}

export function ModelSelectionField({ label, dialogLabel, icon, code, value, fallback, profiles, capability, disabled = false, onChange }: {
  label: string;
  dialogLabel?: string;
  icon?: ReactNode;
  code?: string;
  value: ModelChoice;
  fallback: ModelBinding;
  profiles: ApiProfileView[];
  capability: ApiCapability;
  disabled?: boolean;
  onChange: (value: ModelChoice) => void;
}) {
  const { t } = useTranslation();
  const localCatalog = useLocalLlamaModels();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(value);
  const triggerRef = useRef<HTMLButtonElement>(null);

  const resolved = resolveModelSelection(value, fallback);
  const eligibleLocal = localLlamaModelsForCapability(localCatalog.models, capability);
  const resolvedLocal = isLocalBinding(capability, resolved);
  const resolvedPlamo = capability === "text_translation" && resolved.backend === "plamo_local";
  const resolvedLocalModel = resolvedLocal && !resolvedPlamo
    ? eligibleLocal.find((item) => item.id === resolved.model)
    : undefined;
  const profile = profiles.find((item) => item.id === resolved.profile_id);
  const unavailable = resolvedPlamo
    ? false
    : resolvedLocal
      ? !localCatalog.loading && (!resolvedLocalModel || resolvedLocalModel.status === "missing")
      : Boolean(resolved.profile_id && (!profile || !profileSupportsCapability(profile, capability)
        || (profile.status && profile.status !== "ready")));

  const draftResolved = resolveModelSelection(draft, fallback);
  const draftLocal = isLocalBinding(capability, draftResolved);
  const draftPlamo = capability === "text_translation" && draftResolved.backend === "plamo_local";
  const draftProfile = profiles.find((item) => item.id === draftResolved.profile_id);
  const modelRequired = !draftLocal && (capability !== "text_translation" || draftProfile?.capabilities.supports_model_listing);
  const canSave = draftPlamo || (draftLocal
    ? Boolean(draftResolved.model.trim() && eligibleLocal.some((item) => item.id === draftResolved.model))
    : Boolean(draftProfile && profileSupportsCapability(draftProfile, capability)
      && (!modelRequired || draftResolved.model.trim())));

  const changeSource = (useDefaultModel: boolean) => setDraft({ ...draft, ...draftResolved, use_default_model: useDefaultModel });
  const dirty = isModelSelectionDirty(value, draft, fallback);
  const targetTitle = dialogLabel ?? label;
  return <div className="model-selection-field">
    <div className="model-selection-copy">
      <div className="model-selection-identity">
        {icon && <span className="model-selection-icon" aria-hidden="true">{icon}</span>}
        <div className="model-selection-title">
          <strong>{label}</strong>
          {code && <code className="model-selection-code">{code}</code>}
        </div>
      </div>
      <div className="model-selection-summary">
        <span className={unavailable ? "api-model-catalog-error" : (!resolved.profile_id && !resolvedPlamo) ? "model-selection-unconfigured" : undefined}>
          {modelBindingLabel(resolved, profiles, t("settings.apiManagement.notConfigured"), localCatalog.models)}
        </span>
        <div className="model-selection-badges">
          <small className={`model-selection-badge ${value.use_default_model ? "default" : "independent"}`}>
            {t(`settings.modelAssignments.${value.use_default_model ? "followingDefault" : "independent"}`)}
          </small>
          {unavailable && <small className="model-selection-badge error">{t("settings.modelAssignments.unavailable")}</small>}
        </div>
      </div>
    </div>
    <button ref={triggerRef} className="secondary-button model-selection-change" type="button" disabled={disabled}
      aria-label={`${t("common.edit")} · ${targetTitle}`} data-tooltip={t("settings.modelAssignments.changeModel")}
      onClick={() => { setDraft(value); setOpen(true); }}><Pencil size={14} /><span>{t("common.edit")}</span></button>
    <SettingsDialog open={open} label={targetTitle} saving={false} dirty={dirty} returnFocusRef={triggerRef} autoFocus
      className="model-selection-dialog" onClose={() => setOpen(false)}>
      {({ requestClose }) => (
        <div className="model-selection-dialog-shell">
          <div className="model-selection-dialog-heading">
            <strong>{targetTitle}</strong>
          </div>
          <div className="model-selection-dialog-body" data-floating-boundary>
            <div className="model-source-row">
              <h3 className="model-source-heading">{t("settings.modelAssignments.source")}</h3>
              <ModelSourceToggle useDefaultModel={Boolean(draft.use_default_model)}
                label={t("settings.modelAssignments.source")} onChange={changeSource} />
            </div>
            {draft.use_default_model && <div className="model-selection-inherited-card">
              <span>{t("settings.modelAssignments.followingDefault")}</span>
              <strong>{modelBindingLabel(fallback, profiles, t("settings.apiManagement.notConfigured"), localCatalog.models)}</strong>
            </div>}
            {(!draft.use_default_model || "thinking_enabled" in draft) && <ModelBindingEditor value={draftResolved}
              profiles={profiles} localModels={localCatalog.models} localLoading={localCatalog.loading}
              capability={capability} hideBinding={draft.use_default_model}
              floatingLayer="dialog" onChange={setDraft} />}
          </div>
          <div className="model-default-actions model-selection-dialog-actions">
            <button className="secondary-button" type="button" onClick={requestClose}>{t("common.cancel")}</button>
            <button className="primary-button" type="button"
              disabled={!canSave}
              onClick={() => { onChange(draftResolved); setOpen(false); }}>{t("common.save")}</button>
          </div>
        </div>
      )}
    </SettingsDialog>
  </div>;
}

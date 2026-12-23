import { Check, Cloud, FlaskConical, KeyRound, Pencil, Plus, RefreshCw, Server, Square, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { DiscoveredLanServer } from "../../integrations/types";
import { supportsLlmModels } from "../../providers/api-profile-purpose";
import { ALIBABA_FREE_TIER_ERROR, AlibabaQuotaHelp } from "../../providers/AlibabaQuotaHelp";
import {
  apiProfileDraftFromView,
  apiProfileFromEditorDraft,
  createApiProfileDraft,
  type ApiProfileEditorDraft,
} from "../../providers/api-profile-draft";
import { profileEnabledCapabilities, providerCapabilities, providerDefinition } from "../../providers/provider-catalog";
import { providerIcon } from "../../providers/provider-icon";
import { recognitionServicesForProfile, selectRecognitionProfile } from "../../providers/recognition-services";
import { localizedLanguageName } from "../../translation/translation-languages";
import type {
  ApiCapability,
  ApiProfileView,
  ApiProfileUsage,
  ProviderDefinition,
} from "../../providers/types";
import type { Settings } from "../types";
import { ConfirmDialog } from "../../shared/ui/ConfirmDialog";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { formatLocalizedList } from "../../i18n/format-list";
import { ApiProfileEditor } from "../api/ApiProfileEditor";
import { API_CAPABILITY_ICONS, type ApiCapabilityTests } from "../api/ApiCapabilitySelector";
import { SettingsDialog } from "../../shared/ui/SettingsDialog";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { isLocalLlamaProfile } from "../local-llama-api";
import { useApiProfiles } from "../useApiProfiles";

function normalizeLanFingerprint(value?: string | null): string {
  return (value ?? "").replace(/[:\s-]/g, "").toLowerCase();
}

function capabilitiesFromLanCaps(caps: string[], fallback: ApiCapability[]): ApiCapability[] {
  const mapped = new Set<ApiCapability>();
  for (const raw of caps) {
    const cap = raw.trim().toLowerCase();
    if (cap === "asr") mapped.add("speech_to_text");
    else if (cap === "plamo") mapped.add("text_translation");
    else if (cap === "llama") {
      mapped.add("text_generation");
      mapped.add("text_translation");
      mapped.add("image_understanding");
    }
  }
  const filtered = fallback.filter((cap) => mapped.has(cap));
  return filtered.length > 0 ? filtered : fallback;
}

function apiProfileDraftSnapshot(draft: ApiProfileEditorDraft): string {
  return JSON.stringify({
    name: draft.name,
    provider: draft.provider,
    enabled_capabilities: draft.enabled_capabilities,
    base_url: draft.base_url,
    api_key: draft.api_key,
    preset_id: draft.preset_id ?? "",
    auth_mode: draft.auth_mode,
    timeout_ms: draft.timeout_ms,
    headers: draft.headers,
    fields: draft.fields,
  });
}

export function ApiProfileEditorDialog({
  open = true,
  draft,
  saving,
  credential,
  providerDefinitions,
  error,
  errorField,
  warning,
  capabilityTests,
  capabilityFeedback,
  returnFocusRef,
  onChange,
  onSave,
  onClose,
  onRemoveCredential,
}: {
  open?: boolean;
  draft: ApiProfileEditorDraft | null;
  saving: boolean;
  credential?: ApiProfileView["credential"];
  providerDefinitions: ProviderDefinition[];
  error: string;
  errorField?: string;
  warning: string;
  capabilityTests?: ApiCapabilityTests;
  capabilityFeedback?: ReactNode;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onChange: (draft: ApiProfileEditorDraft) => void;
  onSave: () => void;
  onClose: () => void;
  onRemoveCredential?: () => void;
}) {
  const { t } = useTranslation();
  const isOpen = open && Boolean(draft);
  const wasOpenRef = useRef(false);
  const initialSnapshotRef = useRef("");
  if (isOpen && !wasOpenRef.current && draft) {
    initialSnapshotRef.current = apiProfileDraftSnapshot(draft);
  }
  wasOpenRef.current = isOpen;
  const dirty = draft ? initialSnapshotRef.current !== apiProfileDraftSnapshot(draft) : false;

  return (
    <SettingsDialog
      open={isOpen}
      label={t(draft?.id ? "settings.apiManagement.editProfile" : "settings.apiManagement.addProfile")}
      saving={saving}
      dirty={dirty}
      returnFocusRef={returnFocusRef}
      onClose={onClose}
    >
      {({ requestClose }) => draft && (
        <ApiProfileEditor
          draft={draft}
          saving={saving}
          credential={credential}
          providerDefinitions={providerDefinitions}
          floatingSelects
          error={error}
          errorField={errorField}
          warning={warning}
          capabilityTests={capabilityTests}
          capabilityFeedback={capabilityFeedback}
          onChange={onChange}
          onSave={onSave}
          onCancel={requestClose}
          onRemoveCredential={onRemoveCredential}
        />
      )}
    </SettingsDialog>
  );
}

export function ApiManagementSettingsSection({
  settings,
  onRefreshSettings,
  onOpenRecognition,
  embedded = false,
}: {
  settings: Settings;
  onRefreshSettings: () => Promise<void>;
  onOpenRecognition: () => void;
  embedded?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const profiles = useApiProfiles(onRefreshSettings);
  const confirmAction = useConfirmAction();
  const [editor, setEditor] = useState<ApiProfileEditorDraft | null>(null);
  const [testingCapability, setTestingCapability] = useState<ApiCapability | null>(null);
  const [pendingRemoval, setPendingRemoval] = useState<{
    profile: ApiProfileView;
    message: string;
  } | null>(null);
  const [pendingUpdate, setPendingUpdate] = useState<{ draft: ApiProfileEditorDraft; message: string } | null>(null);
  const [removing, setRemoving] = useState(false);
  const [discoveredLan, setDiscoveredLan] = useState<DiscoveredLanServer[]>([]);
  const [scanningLan, setScanningLan] = useState(false);
  const [scanLanDone, setScanLanDone] = useState(false);
  const [scanLanError, setScanLanError] = useState("");
  const [localLanFingerprint, setLocalLanFingerprint] = useState("");
  const [pairingFp, setPairingFp] = useState<string | null>(null);
  const [pinInput, setPinInput] = useState("");
  const [pinBusy, setPinBusy] = useState(false);
  const [pinRequestState, setPinRequestState] = useState<"idle" | "requesting" | "sent" | "unsupported">("idle");
  const [pinError, setPinError] = useState("");
  const editorTriggerRef = useRef<HTMLButtonElement>(null);
  const removalTriggerRef = useRef<HTMLButtonElement>(null);
  const pinInputRef = useRef<HTMLInputElement>(null);
  const mountedRef = useRef(true);
  const scanRequestIdRef = useRef(0);
  const pinRequestIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      scanRequestIdRef.current += 1;
      pinRequestIdRef.current += 1;
    };
  }, []);

  useEffect(() => {
    if (pairingFp) {
      pinInputRef.current?.focus({ preventScroll: true });
    }
  }, [pairingFp]);
  const locked = profiles.isBusy("create");
  const visibleProfiles = profiles.profiles.filter((profile) => !isLocalLlamaProfile(profile));
  const vrcsLanDefinition = providerDefinition(profiles.providerDefinitions, "vrcs_lan");
  const vrcsLanCapabilities = providerCapabilities(vrcsLanDefinition);
  const addedLanFingerprints = new Set(
    visibleProfiles
      .filter((profile) => profile.provider === "vrcs_lan")
      .map((profile) => normalizeLanFingerprint(profile.tls_cert_sha256))
      .filter(Boolean),
  );
  const unaddedLanServers = discoveredLan.filter((server) => {
    const fp = normalizeLanFingerprint(server.tls_cert_sha256);
    return Boolean(fp) && !addedLanFingerprints.has(fp) && fp !== localLanFingerprint;
  });

  const scanLanServers = async () => {
    const requestId = ++scanRequestIdRef.current;
    setScanningLan(true);
    setScanLanDone(false);
    setScanLanError("");
    try {
      const servers = await integrationsApi.discoverLanServers();
      if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
      setDiscoveredLan(servers);
      setScanLanDone(true);
    } catch {
      if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
      setScanLanError(t("settings.apiManagement.lanScanFailed"));
    } finally {
      if (mountedRef.current && scanRequestIdRef.current === requestId) {
        setScanningLan(false);
      }
    }
  };

  useEffect(() => {
    if (!settings.lan_server?.enabled) {
      setLocalLanFingerprint("");
      return;
    }
    let cancelled = false;
    void integrationsApi.lanServerRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setLocalLanFingerprint(normalizeLanFingerprint(status.cert_fingerprint));
        }
      },
      () => {
        if (!cancelled) setLocalLanFingerprint("");
      },
    );
    return () => { cancelled = true; };
  }, [settings.lan_server?.enabled]);

  const pinDigits = pinInput.replace(/\D/g, "").slice(0, 6);

  const requestServerPin = async (server: DiscoveredLanServer) => {
    const requestId = ++pinRequestIdRef.current;
    setPinRequestState("requesting");
    setPinError("");
    profiles.clearEditorError();
    try {
      await integrationsApi.requestLanServerPairPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
      });
      if (pinRequestIdRef.current === requestId) {
        setPinRequestState("sent");
      }
    } catch (err) {
      if (pinRequestIdRef.current !== requestId) return;
      const code = (err as { code?: string } | null)?.code;
      if (code === "lan_pair.request_unsupported") {
        setPinRequestState("unsupported");
        return;
      }
      setPinRequestState("idle");
      const key = code === "lan_pair.rate_limited"
        ? "rate_limited"
        : code === "lan_pair.unreachable"
          ? "unreachable"
          : "failed";
      const base = t(`settings.apiManagement.lanPinErrors.${key}`);
      const detail = (err as { detail?: string } | null)?.detail?.trim();
      setPinError((key === "unreachable" || key === "failed") && detail ? `${base} (${detail})` : base);
    }
  };

  const pairDiscoveredServer = async (server: DiscoveredLanServer) => {
    if (pinDigits.length !== 6 || pinBusy || locked) return;
    setPinBusy(true);
    setPinError("");
    profiles.clearEditorError();
    try {
      const result = await integrationsApi.pairLanServerWithPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
        pin: pinDigits,
      });
      const draft = createApiProfileDraft(profiles.providerDefinitions, "vrcs_lan");
      const enabledCaps = capabilitiesFromLanCaps(server.caps, vrcsLanCapabilities);
      const profileInput = apiProfileFromEditorDraft({
        ...draft,
        name: result.node_name || server.name || t("settings.system.lanServer.defaultNodeName"),
        base_url: server.base_url,
        enabled_capabilities: enabledCaps,
        fields: { ...draft.fields, tls_cert_sha256: server.tls_cert_sha256 },
      });
      const created = await profiles.create(profileInput, result.token);
      if (created) {
        pinRequestIdRef.current += 1;
        setPairingFp(null);
        setPinInput("");
        setPinRequestState("idle");
        setPinError("");
      }
    } catch (err) {
      const code = (err as { code?: string } | null)?.code;
      const key = code === "lan_pair.wrong_pin"
        ? "wrong_pin"
        : code === "lan_pair.not_active"
          ? "not_active"
          : code === "lan_pair.too_many_attempts"
            ? "too_many_attempts"
            : code === "lan_pair.invalid_pin"
              ? "invalid_pin"
              : code === "lan_pair.unreachable"
                ? "unreachable"
                : "failed";
      const base = t(`settings.apiManagement.lanPinErrors.${key}`);
      const detail = (err as { detail?: string } | null)?.detail?.trim();
      setPinError((key === "unreachable" || key === "failed") && detail ? `${base} (${detail})` : base);
    } finally {
      setPinBusy(false);
    }
  };
  const editingProfile = editor?.id
    ? visibleProfiles.find((profile) => profile.id === editor.id && !profile.managed)
    : undefined;
  const editingFeedback = editingProfile && profiles.rowFeedback[editingProfile.id];
  const testableCapabilities = editingProfile ? profileEnabledCapabilities(editingProfile).filter(
    (capability) => capability !== "speech_to_text"
      || recognitionServicesForProfile(editingProfile, profiles.providerDefinitions).length > 0,
  ) : [];
  const testBusy = Boolean(editingProfile && profiles.isBusy(editingProfile.id));
  const testRequiresSave = Boolean(editingProfile && editor && (editor.api_key.trim()
    || JSON.stringify(apiProfileFromEditorDraft(editor)) !== JSON.stringify(apiProfileFromEditorDraft(
      apiProfileDraftFromView(editingProfile, profiles.providerDefinitions),
    ))));
  const credentialReadyForTest = editingProfile && (!editingProfile.capabilities.requires_api_key || editingProfile.credential.configured);
  const editorModels = editingProfile ? profiles.modelCatalogs[editingProfile.id] : undefined;
  const capabilityTests: ApiCapabilityTests | undefined = editingProfile && editor
    ? Object.fromEntries(testableCapabilities.map((capability) => {
      const label = capability === "speech_to_text" ? "testAsr" : capability === "text_translation" ? "testTranslation"
        : capability === "image_understanding" ? "testImage" : "testText";
      const testing = profiles.isTesting(editingProfile.id) && testingCapability === capability;
      const actionLabel = t(`settings.apiManagement.${testing ? "cancelTest" : label}`);
      return [capability,
        <button className="api-row-icon-button api-profile-test-button" type="button"
          aria-label={actionLabel}
          data-tooltip={actionLabel}
          disabled={!testing && (testBusy || testRequiresSave || !credentialReadyForTest
            || !editor.enabled_capabilities.includes(capability))}
          onClick={() => {
            if (testing) { profiles.cancelTest(editingProfile.id); return; }
            setTestingCapability(capability);
            void profiles.test(editingProfile.id, capability,
              capability === "speech_to_text" ? selectRecognitionProfile(
                settings.asr, editingProfile.id, profiles.profiles, profiles.providerDefinitions,
              ).backend : undefined);
          }}
        >{testing ? <Square size={15} aria-hidden="true" /> : <FlaskConical size={15} aria-hidden="true" />}</button>,
      ];
    })) : undefined;
  const usageLabel = (usage: ApiProfileUsage) => {
    const details = [
      usage.preset_name,
      usage.scope === "model_selection" ? t("settings.modelAssignments.models")
        : usage.scope ? t(`settings.translation.contextSources.${usage.scope}`) : "",
      usage.index !== undefined ? `#${usage.index + 1}` : "",
      usage.target_language ? localizedLanguageName(usage.target_language, i18n.language) : "",
    ].filter(Boolean).join(" · ");
    return t(`settings.apiManagement.usages.${usage.kind}`) + (details ? ` (${details})` : "");
  };
  const locale = i18n.resolvedLanguage ?? i18n.language ?? "en-US";
  const affectedFeatures = formatLocalizedList(
    (editingProfile?.usages ?? [])
      .filter((usage) => editor && !editor.enabled_capabilities.includes(usage.capability))
      .map(usageLabel),
    locale,
  );

  const commitEditor = async (draft: ApiProfileEditorDraft) => {
    const profile = apiProfileFromEditorDraft(draft);
    const saved = draft.id
      ? await profiles.update({ id: draft.id, ...profile }, draft.api_key)
      : await profiles.create(profile, draft.api_key);
    if (saved) setEditor(null);
  };

  const saveEditor = async () => {
    if (!editor) return;
    if (editor.id) {
      const preview = await profiles.previewUpdate({ id: editor.id, ...apiProfileFromEditorDraft(editor) }, editor.api_key);
      if (!preview) return;
      if (preview.side_effects.length) {
        setPendingUpdate({
          draft: editor,
          message: t("settings.apiManagement.affectedFeatures", {
            features: formatLocalizedList(preview.side_effects.map(usageLabel), locale),
          }),
        });
        return;
      }
    }
    await commitEditor(editor);
  };

  const confirmUpdate = async () => {
    if (!pendingUpdate) return;
    try {
      await commitEditor(pendingUpdate.draft);
    } finally {
      setPendingUpdate(null);
    }
  };

  const requestRemoval = async (profile: ApiProfileView, button: HTMLButtonElement) => {
    if (profile.managed) return;
    removalTriggerRef.current = button;
    const preview = await profiles.previewDeletion(profile.id);
    if (!preview) return;
    const features = formatLocalizedList(preview.side_effects.map(usageLabel), locale);
    const impact = features ? t("settings.apiManagement.affectedFeatures", { features }) : "";
    setPendingRemoval({
      profile,
      message: t("settings.apiManagement.confirmDelete", { name: profile.name, impact }),
    });
  };

  const confirmRemoval = async () => {
    if (!pendingRemoval || removing) return;
    setRemoving(true);
    try {
      if (await profiles.remove(pendingRemoval.profile.id)) {
        setEditor((current) => current?.id === pendingRemoval.profile.id ? null : current);
      }
    } finally {
      setRemoving(false);
      setPendingRemoval(null);
    }
  };

  return (
    <div className="settings-section settings-section-active api-section" id={embedded ? undefined : "settings-panel-api"} role={embedded ? undefined : "tabpanel"} aria-labelledby={embedded ? undefined : "settings-tab-api"}>
      <div className="section-heading">
        <div className="api-section-heading-actions">
          <button
            className="secondary-button"
            type="button"
            disabled={scanningLan || pinBusy}
            onClick={() => void scanLanServers()}
          >
            <RefreshCw className={scanningLan ? "spin" : undefined} size={15} aria-hidden="true" />
            {t("settings.apiManagement.lanScan")}
          </button>
          <button
            className="primary-button api-add-button"
            type="button"
            disabled={locked || Boolean(editor) || profiles.loading || profiles.providerDefinitions.length === 0}
            onClick={(event) => {
              editorTriggerRef.current = event.currentTarget;
              profiles.clearEditorError();
              pinRequestIdRef.current += 1;
              setPairingFp(null);
              setPinRequestState("idle");
              setPinError("");
              setEditor(createApiProfileDraft(profiles.providerDefinitions));
            }}
          >
            <Plus size={18} aria-hidden="true" />
            {t("settings.apiManagement.addProfile")}
          </button>
        </div>
      </div>
      {scanLanError && (
        <InlineAlert tone="error" compact className="api-model-catalog-error">
          {scanLanError}
        </InlineAlert>
      )}
      {scanLanDone && !scanLanError && unaddedLanServers.length === 0 && (
        <p className="api-environment-note" role="status">{t("settings.apiManagement.lanScanEmpty")}</p>
      )}

      <div className="api-profile-list" aria-busy={profiles.loading || undefined}>
        {profiles.loading && <p className="api-profile-empty">{t("settings.apiManagement.checking")}</p>}
        {!profiles.loading && profiles.catalogError && !visibleProfiles.length && (
          <div className="model-list-error">
            <InlineAlert tone="error" compact className="model-list-error-alert">
              {profiles.catalogError}
            </InlineAlert>
            <div className="model-list-error-actions">
              <button
                className="secondary-button"
                type="button"
                disabled={profiles.loading || profiles.retryingCatalog}
                onClick={() => void profiles.retryCatalog()}
              >
                <RefreshCw className={profiles.retryingCatalog ? "spin" : undefined} size={14} aria-hidden="true" />
                {t("common.retry")}
              </button>
            </div>
          </div>
        )}
        {!profiles.loading && !profiles.catalogError && !visibleProfiles.length && !unaddedLanServers.length && (
          <div className="api-profile-empty">
            <Cloud size={20} aria-hidden="true" />
            <strong>{t("settings.apiManagement.emptyTitle")}</strong>
            <small>{t("settings.apiManagement.emptyDescription")}</small>
          </div>
        )}
        {visibleProfiles.map((profile) => {
          const readOnly = Boolean(profile.managed);
          const definition = providerDefinition(profiles.providerDefinitions, profile.provider);
          const locked = profiles.isBusy(profile.id);
          const isCredentialError = profile.status === "credential_error";
          const isUnsupported = profile.status === "unsupported";
          const isReady = !profile.status || profile.status === "ready";
          const supportsModels = supportsLlmModels(profile);
          const modelCatalog = profiles.modelCatalogs[profile.id];
          const credentialReady = !profile.capabilities.requires_api_key
            || profile.credential.configured;
          const transcriptionActive = profile.active;
          const translationActive = profile.translation_active
            && settings.translation.mode !== "disabled";
          const Logo = providerIcon(profile);
          const initial = (definition?.display_name ?? profile.provider_display_name)
            .trim()
            .charAt(0)
            .toUpperCase();
          const enabledCapabilities = profileEnabledCapabilities(profile);
          const feedback = profiles.rowFeedback[profile.id];
          return (
            <section className={`api-profile-row ${transcriptionActive || translationActive ? "active" : ""}`} aria-label={profile.name} key={profile.id}>
                <div className="api-profile-identity">
                  <span className="api-profile-icon">
                    {Logo ? (
                      <Logo size={18} aria-hidden="true" />
                    ) : profile.provider === "vrcs_lan" ? (
                      <Server size={16} aria-hidden="true" />
                    ) : (
                      <strong aria-hidden="true">{initial}</strong>
                    )}
                  </span>
                  <span>
                    <span className="api-profile-heading">
                      <strong>{profile.name}</strong>
                      {enabledCapabilities.length > 0 && (
                        <span className="api-profile-capability-pills" aria-label={t("settings.apiManagement.capabilities.label")}>
                          {enabledCapabilities.map((capability) => {
                            const Icon = API_CAPABILITY_ICONS[capability];
                            if (!Icon) return null;
                            const label = t(`settings.apiManagement.capabilities.${capability}`);
                            return (
                              <span
                                className="api-capability-pill"
                                key={capability}
                                data-capability={capability}
                                role="img"
                                aria-label={label}
                                data-tooltip={label}
                              >
                                <Icon size={12} aria-hidden="true" />
                              </span>
                            );
                          })}
                        </span>
                      )}
                    </span>
                    {(isCredentialError || isUnsupported) && (
                      <InlineAlert tone="error" compact role="status" className="api-model-catalog-error">
                        {t(`settings.apiManagement.profileStatus.${profile.status}`)}
                      </InlineAlert>
                    )}
                    {feedback && (
                      feedback.failed ? (
                        <InlineAlert tone="error" compact className="api-model-catalog-error">
                          {feedback.message}
                        </InlineAlert>
                      ) : (
                        <small role="status">{feedback.message}</small>
                      )
                    )}
                    {feedback?.code === ALIBABA_FREE_TIER_ERROR && (
                      <AlibabaQuotaHelp
                        detail={feedback.detail}
                        region={profile.region}
                        provider={profile.provider}
                        onChangeSource={onOpenRecognition}
                      />
                    )}
                    {modelCatalog?.error && (
                      <InlineAlert tone="error" compact className="api-model-catalog-error">
                        {modelCatalog.error}
                      </InlineAlert>
                    )}
                  </span>
                </div>
                <div className="api-profile-actions">
                  {isReady && (
                    <>
                      {readOnly && <span className="api-builtin-badge">{t("settings.apiManagement.builtIn")}</span>}
                      {transcriptionActive && (
                        <span className="api-active-badge"><Check size={13} aria-hidden="true" />{t("settings.apiManagement.transcriptionActive")}</span>
                      )}
                      {translationActive && <span className="api-active-badge"><Check size={13} aria-hidden="true" />{t("settings.apiManagement.translationActive")}</span>}
                      {supportsModels && (
                        <button
                          className="api-row-icon-button"
                          type="button"
                          aria-label={t("settings.apiManagement.refreshModels")}
                          data-tooltip={t("settings.apiManagement.refreshModels")}
                          disabled={locked || !credentialReady || modelCatalog?.loading}
                          onClick={() => void profiles.refreshModels(profile.id)}
                        >
                          <RefreshCw className={modelCatalog?.loading ? "spin" : ""} size={15} aria-hidden="true" />
                        </button>
                      )}
                    </>
                  )}
                  {isCredentialError && (
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={locked || profiles.loading || profiles.retryingCatalog}
                      onClick={() => void profiles.retryCatalog()}
                    >
                      <RefreshCw className={profiles.retryingCatalog ? "spin" : undefined} size={14} aria-hidden="true" />
                      {t("common.retry")}
                    </button>
                  )}
                  {(isReady || isCredentialError) && !readOnly && (
                    <button
                      className="api-row-icon-button"
                      type="button"
                      aria-label={t("common.edit")}
                      disabled={locked || Boolean(editor)}
                      onClick={(event) => {
                        editorTriggerRef.current = event.currentTarget;
                        profiles.clearEditorError();
                        setEditor(apiProfileDraftFromView(profile, profiles.providerDefinitions));
                      }}
                    >
                      <Pencil size={15} />
                    </button>
                  )}
                  {!readOnly && (
                    <button className="api-row-icon-button danger" type="button" aria-label={t("common.delete")} disabled={locked} onClick={(event) => void requestRemoval(profile, event.currentTarget)}><Trash2 size={15} /></button>
                  )}
                </div>
            </section>
          );
        })}
        {unaddedLanServers.map((server) => {
          const fp = normalizeLanFingerprint(server.tls_cert_sha256);
          const isPairing = pairingFp === fp;
          const serverCaps = capabilitiesFromLanCaps(server.caps, vrcsLanCapabilities);
          const activePinError = isPairing ? (pinError || profiles.editorError) : "";
          return (
            <section
              className={`api-profile-row api-lan-discovered-row${isPairing ? " is-pairing" : ""}`}
              aria-label={server.name}
              key={fp}
            >
              <div className="api-profile-identity">
                <span className="api-profile-icon">
                  <Server size={16} aria-hidden="true" />
                </span>
                <span>
                  <span className="api-profile-heading">
                    <strong>{server.name}</strong>
                    <span className="api-builtin-badge">{t("settings.apiManagement.lanDiscoveredBadge")}</span>
                    {serverCaps.length > 0 && (
                      <span className="api-profile-capability-pills" aria-label={t("settings.apiManagement.capabilities.label")}>
                        {serverCaps.map((capability) => {
                          const Icon = API_CAPABILITY_ICONS[capability];
                          if (!Icon) return null;
                          const label = t(`settings.apiManagement.capabilities.${capability}`);
                          return (
                            <span
                              className="api-capability-pill"
                              key={capability}
                              data-capability={capability}
                              role="img"
                              aria-label={label}
                              data-tooltip={label}
                            >
                              <Icon size={12} aria-hidden="true" />
                            </span>
                          );
                        })}
                      </span>
                    )}
                  </span>
                  <small>{server.base_url}</small>
                </span>
              </div>
              <div className="api-profile-actions">
                {isPairing ? (
                  <button
                    className="secondary-button"
                    type="button"
                    disabled={pinBusy}
                    onClick={() => {
                      pinRequestIdRef.current += 1;
                      setPairingFp(null);
                      setPinInput("");
                      setPinRequestState("idle");
                      setPinError("");
                      profiles.clearEditorError();
                    }}
                  >
                    {t("common.cancel")}
                  </button>
                ) : (
                  <button
                    className="primary-button"
                    type="button"
                    disabled={locked || pinBusy || Boolean(editor)}
                    onClick={() => {
                      setPairingFp(fp);
                      setPinInput("");
                      setPinError("");
                      profiles.clearEditorError();
                      void requestServerPin(server);
                    }}
                  >
                    <KeyRound size={14} aria-hidden="true" />
                    {t("settings.apiManagement.lanPinPair")}
                  </button>
                )}
              </div>
              <SettingsDisclosure open={isPairing} className="api-lan-row-pin-disclosure">
                <div className="api-lan-pin-panel">
                  <div className="api-lan-pin-header">
                    <span className="api-lan-pin-label">
                      <KeyRound size={14} aria-hidden="true" />
                      <span>
                        {t(
                          pinRequestState === "requesting"
                            ? "settings.apiManagement.lanPinRequesting"
                            : pinRequestState === "sent"
                              ? "settings.apiManagement.lanPinRequested"
                              : "settings.apiManagement.lanPinLabel",
                          { name: server.name },
                        )}
                      </span>
                    </span>
                    <button
                      className="secondary-button api-lan-pin-resend"
                      type="button"
                      disabled={locked || pinBusy || pinRequestState === "requesting"}
                      onClick={() => void requestServerPin(server)}
                    >
                      <RefreshCw size={13} className={pinRequestState === "requesting" ? "spin" : undefined} aria-hidden="true" />
                      {t("settings.apiManagement.lanPinResend")}
                    </button>
                  </div>
                  <div className="external-api-token-input">
                    <input
                      ref={isPairing ? pinInputRef : undefined}
                      className="api-lan-pin-input"
                      type="text"
                      inputMode="numeric"
                      autoComplete="off"
                      spellCheck={false}
                      maxLength={7}
                      value={pinInput}
                      disabled={locked || pinBusy}
                      placeholder={t("settings.apiManagement.lanPinPlaceholder")}
                      aria-label={t("settings.apiManagement.lanPinLabel", { name: server.name })}
                      onChange={(event) => {
                        setPinInput(event.target.value.replace(/\D/g, "").slice(0, 6));
                        setPinError("");
                        profiles.clearEditorError();
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          if (pinDigits.length === 6 && !pinBusy && !locked) {
                            void pairDiscoveredServer(server);
                          }
                        }
                      }}
                    />
                    <button
                      className="primary-button"
                      type="button"
                      disabled={locked || pinBusy || pinDigits.length !== 6}
                      onClick={() => void pairDiscoveredServer(server)}
                    >
                      {pinBusy && <RefreshCw size={14} className="spin" aria-hidden="true" />}
                      {pinBusy ? t("settings.apiManagement.lanPinPairing") : t("settings.apiManagement.lanPinPair")}
                    </button>
                  </div>
                  {activePinError && (
                    <InlineAlert tone="error" compact className="api-model-catalog-error">
                      {activePinError}
                    </InlineAlert>
                  )}
                </div>
              </SettingsDisclosure>
            </section>
          );
        })}
      </div>
      <ApiProfileEditorDialog
        open={Boolean(editor)}
        draft={editor}
        saving={editor ? profiles.isBusy(editor.id ?? "create") : false}
        error={profiles.editorError}
        errorField={profiles.editorErrorField}
        warning={affectedFeatures ? t("settings.apiManagement.affectedFeatures", { features: affectedFeatures }) : ""}
        capabilityTests={capabilityTests}
        capabilityFeedback={editingProfile && (
          <div className="api-profile-tests">
            {testRequiresSave && <small className="api-environment-note">{t("settings.apiManagement.saveBeforeTest")}</small>}
            {editingFeedback && (
              editingFeedback.failed ? (
                <InlineAlert tone="error" compact className="api-model-catalog-error">
                  {editingFeedback.message}
                </InlineAlert>
              ) : (
                <small className="api-environment-note" role="status">
                  {editingFeedback.message}
                </small>
              )
            )}
            {editingFeedback?.code === ALIBABA_FREE_TIER_ERROR && (
              <AlibabaQuotaHelp
                detail={editingFeedback.detail}
                region={editingProfile.region}
                provider={editingProfile.provider}
                onChangeSource={onOpenRecognition}
              />
            )}
            {editorModels?.error && (
              <InlineAlert tone="error" compact className="api-model-catalog-error">
                {editorModels.error}
              </InlineAlert>
            )}
          </div>
        )}
        credential={editingProfile?.credential}
        providerDefinitions={profiles.providerDefinitions}
        returnFocusRef={editorTriggerRef}
        onChange={(draft) => { profiles.clearEditorError(); setEditor(draft); }}
        onSave={() => void saveEditor()}
        onClose={() => setEditor(null)}
        onRemoveCredential={editingProfile
          ? () => confirmAction.confirm({
            title: t("settings.apiManagement.removeCredential"),
            message: t("settings.apiManagement.removeCredentialConfirm", { name: editingProfile.name }),
            confirmLabel: t("settings.apiManagement.removeCredential"),
            icon: <Trash2 size={15} aria-hidden="true" />,
            onConfirm: () => profiles.removeCredential(editingProfile.id),
          })
          : undefined}
      />
      {confirmAction.dialog}
      <ConfirmDialog
        open={Boolean(pendingRemoval)}
        title={t("common.delete")}
        message={pendingRemoval?.message ?? ""}
        confirmLabel={t("common.delete")}
        busy={removing}
        icon={<Trash2 size={16} />}
        returnFocusRef={removalTriggerRef}
        onClose={() => setPendingRemoval(null)}
        onConfirm={confirmRemoval}
      />
      <ConfirmDialog
        open={Boolean(pendingUpdate)}
        title={t("settings.apiManagement.editProfile")}
        message={pendingUpdate?.message ?? ""}
        confirmLabel={t("common.save")}
        busy={pendingUpdate ? profiles.isBusy(pendingUpdate.draft.id ?? "create") : false}
        onClose={() => setPendingUpdate(null)}
        onConfirm={confirmUpdate}
      />
      {profiles.message && !(profiles.messageIsError && !profiles.loading && profiles.catalogError && !visibleProfiles.length) && (
        profiles.messageIsError ? (
          <InlineAlert tone="error" compact className="api-credential-message is-error">
            {profiles.message}
          </InlineAlert>
        ) : (
          <small className="api-credential-message" role="status">
            {profiles.message}
          </small>
        )
      )}
    </div>
  );
}

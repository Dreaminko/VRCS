import { Check, KeyRound, Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { DiscoveredLanServer } from "../../integrations/types";
import {
  apiProfileDraftErrors,
  createApiProfileDraft,
  parseVrcsLanPairingCode,
  toggleDraftCapability,
  type ApiProfileEditorDraft,
} from "../../providers/api-profile-draft";
import {
  groupedProviderOptions,
  providerCapabilities,
  providerDefinition,
} from "../../providers/provider-catalog";
import { ProviderIconBadge } from "../../providers/ProviderIconBadge";
import type {
  ApiAuthMode,
  ApiCapability,
  ApiProfileView,
  ProviderConnectionField,
  ProviderDefinition,
} from "../../providers/types";
import { Select } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { ApiCapabilitySelector, type ApiCapabilityTests } from "./ApiCapabilitySelector";
import { CapabilityNotice, usePlatformCapabilities } from "../../core-client/capabilities";
import { InlineAlert } from "../../shared/ui/InlineAlert";

export function ApiProfileEditor({
  draft,
  saving,
  credential,
  providerDefinitions,
  requireCredential = false,
  requiredCapability,
  floatingSelects = false,
  error,
  errorField,
  warning,
  capabilityTests,
  capabilityFeedback,
  onChange,
  onSave,
  onCancel,
  onRemoveCredential,
}: {
  draft: ApiProfileEditorDraft;
  saving: boolean;
  credential?: ApiProfileView["credential"];
  providerDefinitions: ProviderDefinition[];
  requireCredential?: boolean;
  requiredCapability?: ApiCapability;
  floatingSelects?: boolean;
  error?: string;
  errorField?: string;
  warning?: string;
  capabilityTests?: ApiCapabilityTests;
  capabilityFeedback?: ReactNode;
  onChange: (draft: ApiProfileEditorDraft) => void;
  onSave: () => void;
  onCancel?: () => void;
  onRemoveCredential?: () => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const formRef = useRef<HTMLFormElement>(null);
  const [pairingInput, setPairingInput] = useState("");
  const [pairingError, setPairingError] = useState("");
  const [scanningLan, setScanningLan] = useState(false);
  const [discoveredLan, setDiscoveredLan] = useState<DiscoveredLanServer[]>([]);
  const [scanLanDone, setScanLanDone] = useState(false);
  const [scanLanError, setScanLanError] = useState("");
  const [pinInput, setPinInput] = useState("");
  const [pinBusy, setPinBusy] = useState(false);
  const [pinRequestState, setPinRequestState] = useState<"idle" | "requesting" | "sent" | "unsupported">("idle");
  const [pinError, setPinError] = useState("");
  const [pinPairedNotice, setPinPairedNotice] = useState("");
  const [timeoutText, setTimeoutText] = useState(() => (
    Number.isFinite(draft.timeout_ms) ? String(draft.timeout_ms) : ""
  ));
  const autoScannedLanRef = useRef(false);
  const mountedRef = useRef(true);
  const scanRequestIdRef = useRef(0);
  const pinRequestIdRef = useRef(0);
  const pinPairRequestIdRef = useRef(0);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      scanRequestIdRef.current += 1;
      pinRequestIdRef.current += 1;
      pinPairRequestIdRef.current += 1;
    };
  }, []);
  useEffect(() => {
    if (Number.isFinite(draft.timeout_ms)) {
      setTimeoutText((current) => (
        current.trim() !== "" && Number(current) === draft.timeout_ms
          ? current
          : String(draft.timeout_ms)
      ));
    }
  }, [draft.timeout_ms]);
  useEffect(() => {
    if (!errorField || saving) return;
    const field = [...(formRef.current?.querySelectorAll<HTMLElement>("[data-profile-field]") ?? [])]
      .find((element) => element.dataset.profileField === errorField);
    field?.querySelector<HTMLElement>("input:not(:disabled), button:not(:disabled)")?.focus();
  }, [errorField, saving]);
  const editing = Boolean(draft.id);
  const definition = providerDefinition(providerDefinitions, draft.provider);
  const availableCapabilities = providerCapabilities(definition);
  const eligibleDefinitions = requiredCapability
    ? providerDefinitions.filter((item) => providerCapabilities(item).includes(requiredCapability))
    : providerDefinitions;
  const credentialAvailable = credential?.configured || Boolean(draft.api_key.trim());
  const credentialCapability = credential?.reason_code && !credential.storage_available && core?.credentials
    ? { ...core.credentials, available: false, reason_code: credential.reason_code }
    : core?.credentials;
  const errors = apiProfileDraftErrors(
    draft,
    definition,
    Boolean(credential?.configured),
    requireCredential,
  );
  const canSave = (!requiredCapability || draft.enabled_capabilities.includes(requiredCapability))
    && Object.keys(errors).length === 0 && !saving;
  const providerOptions = groupedProviderOptions(eligibleDefinitions, {
    cloud_provider: t("settings.apiManagement.providerCategories.cloudProvider"),
    local_service: t("settings.apiManagement.providerCategories.localService"),
    custom_protocol: t("settings.apiManagement.providerCategories.customProtocol"),
  }).map((option) => ({
    ...option,
    icon: <ProviderIconBadge provider={option.value} label={option.label} />,
  }));
  const showAdvancedHttp = definition?.category === "custom_protocol";
  const applyPairingCode = () => {
    const parsed = parseVrcsLanPairingCode(pairingInput);
    if (!parsed) {
      setPairingError(t("settings.apiManagement.lanPairingInvalid"));
      return;
    }
    setPairingError("");
    pinPairRequestIdRef.current += 1;
    onChange({
      ...draft,
      name: draft.name.trim() ? draft.name : (parsed.name ?? t("settings.system.lanServer.defaultNodeName")),
      base_url: parsed.base_url,
      fields: { ...draft.fields, tls_cert_sha256: parsed.tls_cert_sha256 },
      ...(parsed.api_key ? { api_key: parsed.api_key } : {}),
    });
    setPairingInput("");
  };
  const selectedFingerprint = String(draft.fields.tls_cert_sha256 ?? "").replace(/[:\s-]/g, "").toLowerCase();
  const selectedDiscoveredServer = discoveredLan.find(
    (server) => server.tls_cert_sha256.replace(/[:\s-]/g, "").toLowerCase() === selectedFingerprint,
  ) ?? null;
  const lastDiscoveredListRef = useRef<DiscoveredLanServer[]>([]);
  if (discoveredLan.length > 0) {
    lastDiscoveredListRef.current = discoveredLan;
  }
  const lastDiscoveredServerRef = useRef<DiscoveredLanServer | null>(null);
  if (selectedDiscoveredServer) {
    lastDiscoveredServerRef.current = selectedDiscoveredServer;
  }
  const displayDiscoveredList = discoveredLan.length > 0 ? discoveredLan : lastDiscoveredListRef.current;
  const displayDiscoveredServer = selectedDiscoveredServer ?? lastDiscoveredServerRef.current;

  const runLanScan = () => {
    const requestId = ++scanRequestIdRef.current;
    setScanningLan(true);
    setScanLanDone(false);
    setScanLanError("");
    setPairingError("");
    void integrationsApi.discoverLanServers().then(
      (servers) => {
        if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
        setDiscoveredLan(servers);
        setScanLanDone(true);
      },
      () => {
        if (!mountedRef.current || scanRequestIdRef.current !== requestId) return;
        setDiscoveredLan([]);
        setScanLanDone(false);
        setScanLanError(t("settings.apiManagement.lanScanFailed"));
      },
    ).finally(() => {
      if (mountedRef.current && scanRequestIdRef.current === requestId) {
        setScanningLan(false);
      }
    });
  };

  useEffect(() => {
    if (draft.provider !== "vrcs_lan") {
      autoScannedLanRef.current = false;
      scanRequestIdRef.current += 1;
      pinRequestIdRef.current += 1;
      pinPairRequestIdRef.current += 1;
      setScanningLan(false);
      setScanLanDone(false);
      setScanLanError("");
      setPinBusy(false);
      setPinInput("");
      setPinRequestState("idle");
      setPinError("");
      setPinPairedNotice("");
      return;
    }
    if (!editing && !autoScannedLanRef.current) {
      autoScannedLanRef.current = true;
      runLanScan();
    }
  }, [draft.provider, editing]);

  const requestServerPin = async (server: DiscoveredLanServer) => {
    const requestId = ++pinRequestIdRef.current;
    setPinRequestState("requesting");
    setPinError("");
    setPinPairedNotice("");
    try {
      await integrationsApi.requestLanServerPairPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
      });
      if (mountedRef.current && pinRequestIdRef.current === requestId) {
        setPinRequestState("sent");
      }
    } catch (err) {
      if (!mountedRef.current || pinRequestIdRef.current !== requestId) return;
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

  const pinDigits = pinInput.replace(/\D/g, "").slice(0, 6);
  const pairWithPin = async () => {
    const server = selectedDiscoveredServer;
    if (!server || pinDigits.length !== 6) return;
    const requestId = ++pinPairRequestIdRef.current;
    setPinBusy(true);
    setPinError("");
    setPinPairedNotice("");
    try {
      const result = await integrationsApi.pairLanServerWithPin({
        base_url: server.base_url,
        tls_cert_sha256: server.tls_cert_sha256,
        pin: pinDigits,
      });
      if (!mountedRef.current || pinPairRequestIdRef.current !== requestId) return;
      const resolvedName = draft.name.trim() ? draft.name : (result.node_name || server.name);
      onChange({
        ...draft,
        name: resolvedName,
        base_url: server.base_url,
        fields: { ...draft.fields, tls_cert_sha256: server.tls_cert_sha256 },
        api_key: result.token,
      });
      setPinInput("");
      setPinPairedNotice(t("settings.apiManagement.lanPinPaired", { name: resolvedName }));
    } catch (err) {
      if (!mountedRef.current || pinPairRequestIdRef.current !== requestId) return;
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
      if (mountedRef.current && pinPairRequestIdRef.current === requestId) {
        setPinBusy(false);
      }
    }
  };

  return (
    <form ref={formRef} className="api-profile-editor" onSubmit={(event) => { event.preventDefault(); if (canSave) onSave(); }}>
      <div className="api-profile-editor-heading">
        <strong>{t(editing ? "settings.apiManagement.editProfile" : "settings.apiManagement.addProfile")}</strong>
      </div>
      <div className="api-profile-editor-content" data-floating-boundary>
        <div className="api-profile-form-grid">
          <label className="field cloud-text-field" data-profile-field="name">
            <span>{t("settings.apiManagement.profileName")}</span>
            <input
              value={draft.name}
              aria-invalid={errorField === "name"}
              maxLength={50}
              autoFocus
              disabled={saving}
              placeholder={t("settings.apiManagement.profileNamePlaceholder")}
              onChange={(event) => onChange({ ...draft, name: event.target.value })}
            />
          </label>
          <Select
            label={t("settings.apiManagement.provider")}
            value={draft.provider}
            options={providerOptions}
            disabled={editing || saving || providerOptions.length === 0}
            floating={floatingSelects ? "dialog" : undefined}
            onChange={(provider) => {
              const next = createApiProfileDraft(eligibleDefinitions, provider);
              onChange({
                ...next,
                name: draft.name,
                enabled_capabilities: requiredCapability && !next.enabled_capabilities.includes(requiredCapability)
                  ? [...next.enabled_capabilities, requiredCapability]
                  : next.enabled_capabilities,
              });
            }}
          />

          {(availableCapabilities.length > 1 || capabilityTests) && (
            <ApiCapabilitySelector
              available={availableCapabilities}
              enabled={draft.enabled_capabilities}
              disabled={saving}
              requiredCapability={requiredCapability}
              onToggle={(capability) => onChange(toggleDraftCapability(draft, capability))}
              tests={capabilityTests}
            >
              {capabilityFeedback}
            </ApiCapabilitySelector>
          )}

          {draft.provider === "vrcs_lan" && (
            <div className="api-lan-pairing-field">
              <div className="api-profile-headers-heading">
                <span>{t("settings.apiManagement.lanPairingTitle")}</span>
                <button
                  className="secondary-button api-add-header-button"
                  type="button"
                  disabled={saving || scanningLan || pinBusy}
                  onClick={runLanScan}
                >
                  <RefreshCw size={14} className={scanningLan ? "spin" : undefined} aria-hidden="true" />
                  {t("settings.apiManagement.lanScan")}
                </button>
              </div>
              {scanLanError && (
                <InlineAlert tone="error" compact className="api-model-catalog-error">
                  {scanLanError}
                </InlineAlert>
              )}
              {scanLanDone && !scanLanError && discoveredLan.length === 0 && (
                <p className="api-environment-note" role="status">{t("settings.apiManagement.lanScanEmpty")}</p>
              )}
              <SettingsDisclosure open={discoveredLan.length > 0}>
                <div className="api-profile-capability-list">
                  {displayDiscoveredList.map((server) => {
                    const selected = selectedFingerprint === server.tls_cert_sha256.replace(/[:\s-]/g, "").toLowerCase();
                    return (
                      <button
                        key={server.tls_cert_sha256}
                        type="button"
                        className={`api-profile-capability-row api-lan-server-option${selected ? " is-selected" : ""}`}
                        aria-pressed={selected}
                        disabled={saving || pinBusy}
                        onClick={() => {
                          pinPairRequestIdRef.current += 1;
                          setPinError("");
                          setPinPairedNotice("");
                          setPinInput("");
                          onChange({
                            ...draft,
                            name: draft.name.trim() ? draft.name : server.name,
                            base_url: server.base_url,
                            fields: { ...draft.fields, tls_cert_sha256: server.tls_cert_sha256 },
                          });
                          if (!selected) {
                            void requestServerPin(server);
                          }
                        }}
                      >
                        <span className="api-profile-capability-icon" aria-hidden="true">
                          <Server size={16} />
                        </span>
                        <span className="api-profile-capability-copy">
                          <strong>{server.name}</strong>
                          <small>{server.base_url}{server.caps.length > 0 ? ` · ${server.caps.join(", ")}` : ""}</small>
                        </span>
                        {selected && <Check size={15} className="api-lan-server-check" aria-hidden="true" />}
                      </button>
                    );
                  })}
                </div>
              </SettingsDisclosure>
              <SettingsDisclosure open={Boolean(selectedDiscoveredServer)}>
                {displayDiscoveredServer && (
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
                            { name: displayDiscoveredServer.name },
                          )}
                        </span>
                      </span>
                      <button
                        className="secondary-button api-lan-pin-resend"
                        type="button"
                        disabled={saving || pinBusy || pinRequestState === "requesting"}
                        onClick={() => void requestServerPin(displayDiscoveredServer)}
                      >
                        <RefreshCw size={13} className={pinRequestState === "requesting" ? "spin" : undefined} aria-hidden="true" />
                        {t("settings.apiManagement.lanPinResend")}
                      </button>
                    </div>
                    <div className="external-api-token-input">
                      <input
                        className="api-lan-pin-input"
                        type="text"
                        inputMode="numeric"
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={7}
                        value={pinInput}
                        disabled={saving || pinBusy}
                        placeholder={t("settings.apiManagement.lanPinPlaceholder")}
                        aria-label={t("settings.apiManagement.lanPinLabel", { name: displayDiscoveredServer.name })}
                        onChange={(event) => {
                          setPinInput(event.target.value.replace(/\D/g, "").slice(0, 6));
                          setPinError("");
                          setPinPairedNotice("");
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") {
                            event.preventDefault();
                            if (pinDigits.length === 6 && !pinBusy) void pairWithPin();
                          }
                        }}
                      />
                      <button
                        className="primary-button"
                        type="button"
                        disabled={saving || pinBusy || pinDigits.length !== 6}
                        onClick={() => void pairWithPin()}
                      >
                        {pinBusy && <RefreshCw size={14} className="spin" aria-hidden="true" />}
                        {pinBusy ? t("settings.apiManagement.lanPinPairing") : t("settings.apiManagement.lanPinPair")}
                      </button>
                    </div>
                    {pinError && (
                      <InlineAlert tone="error" compact className="api-model-catalog-error">
                        {pinError}
                      </InlineAlert>
                    )}
                    {pinPairedNotice && (
                      <p className="api-credential-message" role="status">{pinPairedNotice}</p>
                    )}
                  </div>
                )}
              </SettingsDisclosure>
              <small className="api-environment-note">{t("settings.apiManagement.lanManualPairingLabel")}</small>
              <div className="external-api-token-input">
                <input
                  value={pairingInput}
                  autoComplete="off"
                  spellCheck={false}
                  disabled={saving}
                  placeholder="vrcs-lan://192.168.1.10:8769?fp=...#token=..."
                  aria-label={t("settings.apiManagement.lanManualPairingLabel")}
                  onChange={(event) => {
                    setPairingInput(event.target.value);
                    setPairingError("");
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      if (pairingInput.trim()) applyPairingCode();
                    }
                  }}
                />
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving || !pairingInput.trim()}
                  onClick={applyPairingCode}
                >
                  {t("settings.apiManagement.lanPairingApply")}
                </button>
              </div>
              {pairingError && (
                <InlineAlert tone="error" compact className="api-model-catalog-error">
                  {pairingError}
                </InlineAlert>
              )}
            </div>
          )}

          {definition?.connection.base_url.mode === "editable" && (
            <label className="field cloud-text-field api-compatible-url-field" data-profile-field="base_url">
              <span>{t("settings.apiManagement.baseUrl")}</span>
              <input
                className={draft.provider === "vrcs_lan" ? "api-profile-mono-input" : undefined}
                type="url"
                value={draft.base_url}
                aria-invalid={Boolean(errors.base_url) || errorField === "base_url"}
                disabled={saving}
                spellCheck={false}
                placeholder={definition.connection.base_url.default ?? "https://api.example.com/v1"}
                onChange={(event) => onChange({ ...draft, base_url: event.target.value })}
              />
            </label>
          )}

          {(definition?.connection.fields ?? []).map((field) => (
            <ConnectionField
              key={field.id}
              field={field}
              value={draft.fields[field.id] ?? ""}
              disabled={saving}
              invalid={Boolean(errors[field.id]) || errorField === field.id}
              floating={floatingSelects ? "dialog" : undefined}
              onChange={(value) => onChange({
                ...draft,
                fields: { ...draft.fields, [field.id]: value },
              })}
            />
          ))}

          {(definition?.connection.auth_modes.length ?? 0) > 1 && (
            <Select
              label={t("settings.apiManagement.authentication")}
              value={draft.auth_mode}
              options={(definition?.connection.auth_modes ?? []).map((mode) => ({
                value: mode,
                label: t(`settings.apiManagement.authModes.${mode}`),
              }))}
              disabled={saving}
              floating={floatingSelects ? "dialog" : undefined}
              onChange={(value) => onChange({ ...draft, auth_mode: value as ApiAuthMode, api_key: value === "none" ? "" : draft.api_key })}
            />
          )}

          {definition && (
            <label className="field cloud-text-field" data-profile-field="timeout_ms">
              <span>{t("settings.apiManagement.timeout")}</span>
              <input
                type="number"
                min={1000}
                max={120000}
                step={1000}
                value={timeoutText}
                aria-invalid={Boolean(errors.timeout_ms) || errorField === "timeout_ms"}
                disabled={saving}
                onChange={(event) => {
                  const raw = event.target.value;
                  setTimeoutText(raw);
                  const trimmed = raw.trim();
                  if (!trimmed) {
                    onChange({ ...draft, timeout_ms: Number.NaN });
                    return;
                  }
                  const parsed = Number(trimmed);
                  onChange({ ...draft, timeout_ms: Number.isFinite(parsed) ? parsed : Number.NaN });
                }}
              />
            </label>
          )}

          {draft.auth_mode !== "none" && (
            <label className="field cloud-text-field api-profile-key-field" data-profile-field="api_key">
              <span>{t("settings.apiManagement.apiKey")}</span>
              <input
                type="password"
                value={draft.api_key}
                autoComplete="off"
                spellCheck={false}
                disabled={saving || credential?.environment_override || !core?.credentials.supported}
                placeholder={credential?.configured
                  ? t("settings.apiManagement.credentialConfigured")
                  : requireCredential
                    ? t("onboarding.recognition.apiKeyRequired")
                    : t("settings.apiManagement.apiKeyOptional")}
                aria-invalid={(requireCredential && !credentialAvailable) || errorField === "api_key"}
                onChange={(event) => onChange({ ...draft, api_key: event.target.value })}
              />
            </label>
          )}
          {draft.auth_mode !== "none" && <CapabilityNotice capability={credentialCapability} />}
        </div>

        {showAdvancedHttp && (
          <div className="api-profile-headers-field" data-profile-field="headers" aria-invalid={Boolean(errors.headers) || errorField === "headers"}>
            <div className="api-profile-headers-heading">
              <span>{t("settings.apiManagement.customHeaders")}</span>
              <button className="secondary-button api-add-header-button" type="button" disabled={saving || draft.headers.length >= 16} onClick={() => onChange({
                ...draft,
                headers: [...draft.headers, { name: "", value: "" }],
              })}>
                <Plus size={14} aria-hidden="true" />
                {t("settings.apiManagement.addHeader")}
              </button>
            </div>
            <small>{t("settings.apiManagement.customHeadersWarning")}</small>
            <div className="api-profile-header-list">
              {draft.headers.map((header, index) => (
                <div className="api-profile-header-row" key={index}>
                  <input
                    value={header.name}
                    disabled={saving}
                    placeholder={t("settings.apiManagement.headerNamePlaceholder")}
                    onChange={(event) => onChange({
                      ...draft,
                      headers: draft.headers.map((item, itemIndex) => itemIndex === index
                        ? { ...item, name: event.target.value }
                        : item),
                    })}
                  />
                  <input
                    value={header.value}
                    disabled={saving}
                    placeholder="https://example.com"
                    onChange={(event) => onChange({
                      ...draft,
                      headers: draft.headers.map((item, itemIndex) => itemIndex === index
                        ? { ...item, value: event.target.value }
                        : item),
                    })}
                  />
                  <button
                    className="api-profile-header-delete"
                    type="button"
                    aria-label={t("common.delete")}
                    disabled={saving}
                    onClick={() => onChange({
                      ...draft,
                      headers: draft.headers.filter((_, itemIndex) => itemIndex !== index),
                    })}
                  >
                    <Trash2 size={15} aria-hidden="true" />
                  </button>
                </div>
              ))}
            </div>
          </div>
        )}

        {draft.auth_mode !== "none" && credential?.environment_override && (
          <small className="api-environment-note">{t("settings.apiManagement.environmentManaged")}</small>
        )}
        {Object.entries(errors).map(([field, key]) => {
          const connectionField = definition?.connection.fields.find((item) => item.id === field);
          const fieldLabel = t(
            connectionField?.label_key ?? `settings.apiManagement.connectionFields.${field}`,
            { defaultValue: connectionField?.label ?? field },
          );
          return (
            <InlineAlert tone="error" compact className="api-model-catalog-error" key={field}>
              {t(`settings.apiManagement.validation.${key}`, {
                field: fieldLabel,
              })}
            </InlineAlert>
          );
        })}
        {warning && <p className="api-environment-note" role="status">{warning}</p>}
        {error && <InlineAlert tone="error" compact className="api-model-catalog-error">{error}</InlineAlert>}
      </div>
      <div className="api-profile-editor-actions">
        <div>
          {credential?.stored_configured && !credential.environment_override && onRemoveCredential && (
            <button className="secondary-button api-danger-button" type="button" disabled={saving} onClick={onRemoveCredential}>
              {t("settings.apiManagement.removeCredential")}
            </button>
          )}
        </div>
        <div className="settings-inline-actions">
          {onCancel && <button className="secondary-button" type="button" disabled={saving} onClick={onCancel}>{t("common.cancel")}</button>}
          <button className="primary-button" type="submit" disabled={!canSave}>{t("common.save")}</button>
        </div>
      </div>
    </form>
  );
}

function ConnectionField({
  field,
  value,
  disabled,
  invalid,
  floating,
  onChange,
}: {
  field: ProviderConnectionField;
  value: string | number | boolean;
  disabled: boolean;
  invalid: boolean;
  floating?: "dialog";
  onChange: (value: string | number | boolean) => void;
}) {
  const { t } = useTranslation();
  const isNumber = field.type === "number";
  const [numericText, setNumericText] = useState(() => (
    typeof value === "number"
      ? (Number.isFinite(value) ? String(value) : "")
      : String(value)
  ));
  useEffect(() => {
    if (!isNumber) return;
    if (typeof value === "number" && Number.isFinite(value)) {
      setNumericText((current) => (
        current.trim() !== "" && Number(current) === value ? current : String(value)
      ));
    } else if (typeof value === "string") {
      setNumericText(value);
    }
  }, [isNumber, value]);
  const label = t(field.label_key ?? `settings.apiManagement.connectionFields.${field.id}`, { defaultValue: field.label ?? field.id });
  if (field.type === "select" || field.options?.length) {
    return (
      <div data-profile-field={field.id} aria-invalid={invalid}>
        <Select
          label={label}
          value={String(value)}
          options={(field.options ?? []).map((option) => ({ value: option.value, label: option.label }))}
          disabled={disabled}
          floating={floating}
          onChange={onChange}
        />
      </div>
    );
  }
  if (field.type === "boolean") {
    return (
      <div className={`field api-profile-local-field ${disabled ? "disabled" : ""}`} data-profile-field={field.id} aria-invalid={invalid}>
        <span>{label}</span>
        <div className="api-profile-local-control">
          <button
            className="settings-switch-button"
            type="button"
            role="switch"
            aria-checked={Boolean(value)}
            aria-label={label}
            disabled={disabled}
            onClick={() => onChange(!value)}
          >
            <span className="switch-track" aria-hidden="true"><span /></span>
          </button>
        </div>
      </div>
    );
  }
  const isFingerprint = field.id === "tls_cert_sha256";
  return (
    <label className={`field cloud-text-field${isFingerprint ? " api-compatible-url-field" : ""}`} data-profile-field={field.id}>
      <span>{label}</span>
      <input
        className={isFingerprint ? "api-profile-mono-input" : undefined}
        type={isNumber ? "number" : "text"}
        value={isNumber ? numericText : String(value)}
        aria-invalid={invalid}
        min={field.min}
        max={field.max}
        step={field.step}
        required={field.required}
        disabled={disabled}
        spellCheck={false}
        placeholder={field.placeholder}
        onChange={(event) => {
          if (isNumber) {
            const raw = event.target.value;
            setNumericText(raw);
            const trimmed = raw.trim();
            if (!trimmed) {
              onChange("");
              return;
            }
            const parsed = Number(trimmed);
            onChange(Number.isFinite(parsed) ? parsed : raw);
            return;
          }
          onChange(event.target.value);
        }}
      />
    </label>
  );
}

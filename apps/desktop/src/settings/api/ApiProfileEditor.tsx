import { Check, Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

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
import { LanPinPairingPanel } from "./LanPinPairingPanel";
import { normalizeLanFingerprint } from "./lan-pairing-helpers";
import { useLanServerPairing } from "./useLanServerPairing";
import { CapabilityNotice, usePlatformCapabilities } from "../../core-client/capabilities";
import { NumericStepperFrame } from "../../shared/ui/NumericStepper";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { isImeComposingEvent } from "../../shared/lib/ime";

function stepDecimals(step: number): number {
  const text = String(step).toLowerCase();
  const expIndex = text.indexOf("e-");
  if (expIndex >= 0) {
    const baseDecimals = text.slice(0, expIndex).split(".")[1]?.length ?? 0;
    return baseDecimals + Number(text.slice(expIndex + 2));
  }
  return text.split(".")[1]?.length ?? 0;
}

function addWithStep(base: number, delta: number, step: number): number {
  const raw = base + delta;
  const decimals = stepDecimals(step);
  return decimals > 0 ? Number(raw.toFixed(decimals)) : raw;
}

function clampOptional(value: number, min?: number, max?: number): number {
  let next = value;
  if (min !== undefined) next = Math.max(min, next);
  if (max !== undefined) next = Math.min(max, next);
  return next;
}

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
  onRemoveCredential?: (trigger?: HTMLButtonElement | null) => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const formRef = useRef<HTMLFormElement>(null);
  const [pairingInput, setPairingInput] = useState("");
  const [pairingError, setPairingError] = useState("");
  const lanPairing = useLanServerPairing();
  const [timeoutText, setTimeoutText] = useState(() => (
    Number.isFinite(draft.timeout_ms) ? String(draft.timeout_ms) : ""
  ));
  const autoScannedLanRef = useRef(false);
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
    lanPairing.cancelPinPairing();
    onChange({
      ...draft,
      name: draft.name.trim() ? draft.name : (parsed.name ?? t("settings.system.lanServer.defaultNodeName")),
      base_url: parsed.base_url,
      fields: { ...draft.fields, tls_cert_sha256: parsed.tls_cert_sha256 },
      ...(parsed.api_key ? { api_key: parsed.api_key } : {}),
    });
    setPairingInput("");
  };
  const selectedFingerprint = normalizeLanFingerprint(String(draft.fields.tls_cert_sha256 ?? ""));
  const selectedDiscoveredServer = lanPairing.discoveredLan.find(
    (server) => normalizeLanFingerprint(server.tls_cert_sha256) === selectedFingerprint,
  ) ?? null;
  const lastDiscoveredListRef = useRef<DiscoveredLanServer[]>([]);
  if (lanPairing.discoveredLan.length > 0) {
    lastDiscoveredListRef.current = lanPairing.discoveredLan;
  }
  const lastDiscoveredServerRef = useRef<DiscoveredLanServer | null>(null);
  if (selectedDiscoveredServer) {
    lastDiscoveredServerRef.current = selectedDiscoveredServer;
  }
  const displayDiscoveredList = lanPairing.discoveredLan.length > 0 ? lanPairing.discoveredLan : lastDiscoveredListRef.current;
  const displayDiscoveredServer = selectedDiscoveredServer ?? lastDiscoveredServerRef.current;

  const runLanScan = () => {
    setPairingError("");
    void lanPairing.scanLanServers();
  };

  useEffect(() => {
    if (draft.provider !== "vrcs_lan") {
      autoScannedLanRef.current = false;
      lanPairing.resetPairingState();
      return;
    }
    if (!editing && !autoScannedLanRef.current) {
      autoScannedLanRef.current = true;
      setPairingError("");
      void lanPairing.scanLanServers();
    }
  }, [draft.provider, editing, lanPairing.resetPairingState, lanPairing.scanLanServers]);

  const pairWithPin = async () => {
    const server = selectedDiscoveredServer;
    if (!server || saving) return;
    await lanPairing.pairWithPin(server, (result) => {
      const resolvedName = draft.name.trim() ? draft.name : (result.node_name || server.name);
      onChange({
        ...draft,
        name: resolvedName,
        base_url: server.base_url,
        fields: { ...draft.fields, tls_cert_sha256: server.tls_cert_sha256 },
        api_key: result.token,
      });
      return { notice: t("settings.apiManagement.lanPinPaired", { name: resolvedName }) };
    });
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
                  disabled={saving || lanPairing.scanningLan || lanPairing.pinBusy}
                  onClick={runLanScan}
                >
                  <RefreshCw size={14} className={lanPairing.scanningLan ? "spin" : undefined} aria-hidden="true" />
                  {t("settings.apiManagement.lanScan")}
                </button>
              </div>
              {lanPairing.scanLanError && (
                <InlineAlert tone="error" compact className="api-model-catalog-error">
                  {lanPairing.scanLanError}
                </InlineAlert>
              )}
              {lanPairing.scanLanDone && !lanPairing.scanLanError && lanPairing.discoveredLan.length === 0 && (
                <p className="api-environment-note" role="status">{t("settings.apiManagement.lanScanEmpty")}</p>
              )}
              <SettingsDisclosure open={lanPairing.discoveredLan.length > 0}>
                <div className="api-profile-capability-list">
                  {displayDiscoveredList.map((server) => {
                    const selected = selectedFingerprint === normalizeLanFingerprint(server.tls_cert_sha256);
                    return (
                      <button
                        key={server.tls_cert_sha256}
                        type="button"
                        className={`api-profile-capability-row api-lan-server-option${selected ? " is-selected" : ""}`}
                        aria-pressed={selected}
                        disabled={saving || lanPairing.pinBusy}
                        onClick={() => {
                          lanPairing.cancelPinPairing();
                          onChange({
                            ...draft,
                            name: draft.name.trim() ? draft.name : server.name,
                            base_url: server.base_url,
                            fields: { ...draft.fields, tls_cert_sha256: server.tls_cert_sha256 },
                          });
                          if (!selected) {
                            void lanPairing.requestServerPin(server);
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
                  <LanPinPairingPanel
                    serverName={displayDiscoveredServer.name}
                    pinInput={lanPairing.pinInput}
                    pinBusy={lanPairing.pinBusy}
                    pinRequestState={lanPairing.pinRequestState}
                    disabled={saving}
                    error={lanPairing.pinError}
                    notice={lanPairing.pinPairedNotice}
                    onPinChange={lanPairing.updatePinInput}
                    onResendPin={() => void lanPairing.requestServerPin(displayDiscoveredServer)}
                    onSubmitPin={() => void pairWithPin()}
                  />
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

          {definition && (() => {
            const timeoutInvalid = Boolean(errors.timeout_ms) || errorField === "timeout_ms";
            const trimmedTimeout = timeoutText.trim();
            const parsedTimeout = trimmedTimeout !== "" ? Number(trimmedTimeout) : Number.NaN;
            const baseTimeout = Number.isFinite(parsedTimeout)
              ? parsedTimeout
              : (Number.isFinite(draft.timeout_ms)
                ? draft.timeout_ms
                : (definition.connection.default_timeout_ms ?? 8000));
            const stepTimeout = (delta: number) => {
              const next = clampOptional(baseTimeout + delta, 1000, 120000);
              setTimeoutText(String(next));
              onChange({ ...draft, timeout_ms: next });
            };
            return (
              <div className="field cloud-text-field" data-profile-field="timeout_ms">
                <span>{t("settings.apiManagement.timeout")}</span>
                <NumericStepperFrame
                  label={t("settings.apiManagement.timeout")}
                  step={1000}
                  disabled={saving}
                  invalid={timeoutInvalid}
                  canStepUp={!Number.isFinite(parsedTimeout) || parsedTimeout < 120000}
                  canStepDown={!Number.isFinite(parsedTimeout) || parsedTimeout > 1000}
                  className="is-full-width"
                  onStep={stepTimeout}
                >
                  <input
                    type="number"
                    inputMode="numeric"
                    min={1000}
                    max={120000}
                    step={1000}
                    value={timeoutText}
                    aria-label={t("settings.apiManagement.timeout")}
                    aria-invalid={timeoutInvalid}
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
                    onKeyDown={(event) => {
                      if (isImeComposingEvent(event)) return;
                      if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                        event.preventDefault();
                        stepTimeout(event.key === "ArrowUp" ? 1000 : -1000);
                      }
                    }}
                  />
                </NumericStepperFrame>
              </div>
            );
          })()}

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
            <button
              className="secondary-button api-danger-button"
              type="button"
              disabled={saving}
              onClick={(event) => onRemoveCredential(event?.currentTarget)}
            >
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
          options={(field.options ?? []).map((option) => ({
            value: option.value,
            label: t(`settings.apiManagement.connectionFieldOptions.${field.id}.${option.value}`, {
              defaultValue: option.label,
            }),
          }))}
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
  if (isNumber) {
    const numberStep = field.step && field.step > 0 ? field.step : 1;
    const trimmedNumeric = numericText.trim();
    const parsedNumeric = trimmedNumeric !== "" ? Number(trimmedNumeric) : Number.NaN;
    const baseNumeric = Number.isFinite(parsedNumeric)
      ? parsedNumeric
      : (typeof value === "number" && Number.isFinite(value) ? value : (field.min ?? 0));
    const stepNumber = (delta: number) => {
      const next = clampOptional(addWithStep(baseNumeric, delta, numberStep), field.min, field.max);
      setNumericText(String(next));
      onChange(next);
    };
    return (
      <div className="field cloud-text-field" data-profile-field={field.id}>
        <span>{label}</span>
        <NumericStepperFrame
          label={label}
          step={numberStep}
          disabled={disabled}
          invalid={invalid}
          canStepUp={field.max === undefined || !Number.isFinite(parsedNumeric) || parsedNumeric < field.max}
          canStepDown={field.min === undefined || !Number.isFinite(parsedNumeric) || parsedNumeric > field.min}
          className="is-full-width"
          onStep={stepNumber}
        >
          <input
            type="number"
            inputMode={Number.isInteger(numberStep) ? "numeric" : "decimal"}
            value={numericText}
            aria-label={label}
            aria-invalid={invalid}
            min={field.min}
            max={field.max}
            step={field.step}
            required={field.required}
            disabled={disabled}
            spellCheck={false}
            placeholder={field.placeholder}
            onChange={(event) => {
              const raw = event.target.value;
              setNumericText(raw);
              const trimmed = raw.trim();
              if (!trimmed) {
                onChange("");
                return;
              }
              const parsed = Number(trimmed);
              onChange(Number.isFinite(parsed) ? parsed : raw);
            }}
            onKeyDown={(event) => {
              if (isImeComposingEvent(event)) return;
              if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                event.preventDefault();
                stepNumber(event.key === "ArrowUp" ? numberStep : -numberStep);
              }
            }}
          />
        </NumericStepperFrame>
      </div>
    );
  }
  const isFingerprint = field.id === "tls_cert_sha256";
  return (
    <label className={`field cloud-text-field${isFingerprint ? " api-compatible-url-field" : ""}`} data-profile-field={field.id}>
      <span>{label}</span>
      <input
        className={isFingerprint ? "api-profile-mono-input" : undefined}
        type="text"
        value={String(value)}
        aria-invalid={invalid}
        required={field.required}
        disabled={disabled}
        spellCheck={false}
        placeholder={field.placeholder}
        onChange={(event) => onChange(event.target.value)}
      />
    </label>
  );
}

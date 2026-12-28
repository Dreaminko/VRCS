import { Check, Copy, Hash, KeyRound, Layers, Link2, Server, ShieldCheck, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  subscribeCoreLanActiveRequestsUpdated,
  subscribeCoreLanPairingPinUpdated,
  subscribeCoreStreamResync,
} from "../../core-client/useCoreEventStream";
import { integrationsApi } from "../../integrations/api";
import type {
  LanPairingPinStatus,
  LanServerExportsSettings,
  LanServerRuntimeStatus,
  LanServerSettings,
} from "../../integrations/types";
import { localizedError } from "../../shared/app-utils";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { API_CAPABILITY_ICONS } from "../api/ApiCapabilitySelector";
import { PreferenceToggle } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import type { SaveState } from "../settings-types";
import { CollapsibleServerCardHeader } from "./CollapsibleServerCardHeader";
import { ServerTokenSection } from "./ServerTokenSection";
import { deriveRuntimeState } from "./server-card-utils";
import { useServerToken } from "./useServerToken";

export const DEFAULT_LAN_SERVER_SETTINGS: LanServerSettings = {
  enabled: false,
  host: "0.0.0.0",
  port: 8769,
  node_name: "",
  mdns_enabled: true,
  allow_private_networks_only: true,
  exports: {
    asr_qwen: true,
    translation_plamo: true,
    llm_llama: true,
  },
};

const EXPORT_KEYS: readonly (keyof LanServerExportsSettings)[] = [
  "asr_qwen",
  "translation_plamo",
  "llm_llama",
];

const EXPORT_ICONS = {
  asr_qwen: API_CAPABILITY_ICONS.speech_to_text,
  translation_plamo: API_CAPABILITY_ICONS.text_translation,
  llm_llama: API_CAPABILITY_ICONS.text_generation,
} as const;

function buildPairingCode(
  host: string,
  port: number,
  fingerprint: string,
  nodeName: string,
  token: string,
): string {
  const urlHost = host.includes(":") && !host.startsWith("[") ? `[${host}]` : host;
  const params = new URLSearchParams({ fp: fingerprint });
  if (nodeName.trim()) params.set("name", nodeName.trim());
  const hash = token ? `#token=${encodeURIComponent(token)}` : "";
  return `vrcs-lan://${urlHost}:${port}?${params.toString()}${hash}`;
}

export function LanServerSettingsCard({
  config,
  serverPort,
  externalApiEnabled,
  externalApiPort,
  mcpEnabled,
  mcpPort,
  lanDisplayEnabled = false,
  lanDisplayPort = 8770,
  saveState,
  collapsed = false,
  onToggleCollapse,
  onChange,
}: {
  config?: LanServerSettings;
  serverPort: number;
  externalApiEnabled: boolean;
  externalApiPort: number;
  mcpEnabled: boolean;
  mcpPort: number;
  lanDisplayEnabled?: boolean;
  lanDisplayPort?: number;
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<LanServerSettings>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const effective = config ?? DEFAULT_LAN_SERVER_SETTINGS;
  const [runtimeStatus, setRuntimeStatus] = useState<LanServerRuntimeStatus | null>(null);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [portText, setPortText] = useState(String(effective.port));
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");
  const [copyFeedback, setCopyFeedback] = useState("");
  const [copyFeedbackError, setCopyFeedbackError] = useState(false);
  const [copiedKey, setCopiedKey] = useState<"token" | "fingerprint" | "pairing" | "pin" | null>(null);
  const [pairPin, setPairPin] = useState<LanPairingPinStatus | null>(null);
  const [pairPinBusy, setPairPinBusy] = useState(false);
  const [pairPinError, setPairPinError] = useState("");
  const copyTimerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const wsActiveRequestsSeqRef = useRef(0);
  const latestWsActiveRequestsRef = useRef(0);

  const formatCountdown = (seconds: number): string => {
    const clamped = Math.max(0, Math.floor(seconds));
    const mins = Math.floor(clamped / 60);
    const secs = clamped % 60;
    return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  };

  useEffect(() => {
    setHostError("");
  }, [effective.host]);

  useEffect(() => {
    setPortText(String(effective.port));
    setPortError("");
  }, [effective.port]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
    };
  }, []);

  const refreshStatus = useCallback(() => {
    const seqAtStart = wsActiveRequestsSeqRef.current;
    void integrationsApi.lanServerRuntimeStatus().then(
      (status) => {
        if (!mountedRef.current) return;
        const nextStatus = status.state === "running" && wsActiveRequestsSeqRef.current > seqAtStart
          ? { ...status, active_requests: latestWsActiveRequestsRef.current }
          : status;
        setRuntimeStatus(nextStatus);
        setRuntimeStatusError(false);
      },
      () => {
        if (!mountedRef.current) return;
        setRuntimeStatusError(true);
      },
    );
  }, []);

  const token = useServerToken({
    loadStatus: integrationsApi.lanServerTokenStatus,
    saveToken: integrationsApi.saveLanServerToken,
    deleteToken: integrationsApi.deleteLanServerToken,
    translationPrefix: "settings.system.lanServer",
    confirmAction,
    onTokenSaved: refreshStatus,
  });

  useEffect(() => {
    let cancelled = false;
    refreshStatus();
    void integrationsApi.lanServerPairPinStatus().then(
      (status) => { if (!cancelled) setPairPin(status); },
      () => { /* non-fatal */ },
    );
    return () => { cancelled = true; };
  }, [refreshStatus]);

  useEffect(() => subscribeCoreLanPairingPinUpdated(({ status }) => {
    setPairPin(status);
  }), []);

  useEffect(() => subscribeCoreLanActiveRequestsUpdated((activeRequests) => {
    wsActiveRequestsSeqRef.current += 1;
    latestWsActiveRequestsRef.current = activeRequests;
    setRuntimeStatus((current) => (
      current && current.state === "running"
        ? { ...current, active_requests: activeRequests }
        : current
    ));
  }), []);

  useEffect(() => subscribeCoreStreamResync(() => {
    refreshStatus();
  }), [refreshStatus]);

  useEffect(() => {
    if (!effective.enabled || typeof document === "undefined") return;
    const onVisibilityChange = () => {
      if (!document.hidden) {
        refreshStatus();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [effective.enabled, refreshStatus]);

  useEffect(() => {
    if (saveState === "saved") {
      refreshStatus();
      void integrationsApi.lanServerPairPinStatus().then(
        (status) => setPairPin(status),
        () => { /* non-fatal */ },
      );
    }
  }, [saveState, refreshStatus]);

  useEffect(() => {
    if (!pairPin?.active) return;
    const tick = window.setInterval(() => {
      setPairPin((current) => {
        if (!current?.active) return current;
        const next = current.expires_in_seconds - 1;
        return next <= 0
          ? { active: false, pin: null, expires_in_seconds: 0 }
          : { ...current, expires_in_seconds: next };
      });
    }, 1000);
    const poll = window.setInterval(() => {
      void integrationsApi.lanServerPairPinStatus().then(
        (status) => setPairPin(status),
        () => { /* keep local state on transient failure */ },
      );
    }, 3000);
    return () => {
      window.clearInterval(tick);
      window.clearInterval(poll);
    };
  }, [pairPin?.active]);

  const handleEnabledChange = async (enabled: boolean) => {
    if (enabled && !(await token.ensureTokenConfigured())) {
      return;
    }
    onChange({ enabled });
  };

  const copyText = async (
    value: string,
    labelKey: string,
    key: "token" | "fingerprint" | "pairing" | "pin",
    durationMs = 2500,
  ) => {
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error("clipboard_unavailable");
      }
      await navigator.clipboard.writeText(value);
      if (!mountedRef.current) return;
      setCopyFeedbackError(false);
      setCopyFeedback(t(labelKey));
      setCopiedKey(key);
      copyTimerRef.current = window.setTimeout(() => {
        setCopiedKey(null);
        setCopyFeedback("");
        setCopyFeedbackError(false);
        copyTimerRef.current = null;
      }, durationMs);
    } catch {
      if (!mountedRef.current) return;
      setCopiedKey(null);
      setCopyFeedbackError(true);
      setCopyFeedback(t("settings.system.lanServer.copyFailed"));
    }
  };

  const commitPort = () => {
    const port = Number(portText);
    if (!Number.isInteger(port) || port < 1 || port > 65_535) {
      setPortError(t("settings.osc.invalidPort"));
      return;
    }
    if (
      port === serverPort
      || (externalApiEnabled && port === externalApiPort)
      || (mcpEnabled && port === mcpPort)
      || (lanDisplayEnabled && port === lanDisplayPort)
    ) {
      setPortError(t("settings.system.lanServer.portConflict"));
      return;
    }
    setPortError("");
    if (port !== effective.port) onChange({ port });
  };

  const generatePairPin = async () => {
    setPairPinBusy(true);
    setPairPinError("");
    try {
      setPairPin(await integrationsApi.createLanServerPairPin());
    } catch {
      setPairPinError(t("settings.system.lanServer.pinCreateFailed"));
    } finally {
      setPairPinBusy(false);
    }
  };

  const cancelPairPin = async () => {
    setPairPinBusy(true);
    setPairPinError("");
    try {
      const status = await integrationsApi.cancelLanServerPairPin();
      if (mountedRef.current) setPairPin(status);
    } catch {
      if (mountedRef.current) setPairPinError(t("settings.system.lanServer.pinCancelFailed"));
    } finally {
      if (mountedRef.current) setPairPinBusy(false);
    }
  };

  const runtimeState = deriveRuntimeState(effective.enabled, runtimeStatus, runtimeStatusError);
  const connectionState = runtimeState === "running"
    ? "ready"
    : runtimeState === "failed"
      ? "error"
      : runtimeState === "checking"
        ? "checking"
        : "disabled";
  const rawRuntimeError = !runtimeStatusError && runtimeState === "failed"
    ? runtimeStatus?.error?.trim() ?? ""
    : "";
  const runtimeDetail = runtimeStatusError
    ? t("settings.system.lanServer.statusLoadFailed")
    : runtimeState === "running"
      ? t("settings.system.lanServer.runtime.metrics", {
        requests: runtimeStatus?.active_requests ?? 0,
      })
      : runtimeState === "failed"
        ? rawRuntimeError
          ? localizedError(rawRuntimeError, t, "errors.lanServer.startFailed")
          : t("settings.system.lanServer.statusLoadFailed")
        : t("settings.system.lanServer.runtime.checkingDetail");
  const showRuntimeStatus = effective.enabled || !token.tokenMessageError;
  const primaryLanIp = runtimeStatus?.lan_addresses?.[0]
    ?? (effective.host === "0.0.0.0" || effective.host === "::" ? "127.0.0.1" : effective.host);
  const runtimeAddress = runtimeStatus?.address || `${effective.host}:${effective.port}`;
  const fingerprint = runtimeStatus?.cert_fingerprint ?? "";
  const lastGeneratedTokenRef = useRef("");
  if (token.generatedToken) lastGeneratedTokenRef.current = token.generatedToken;
  const lastFingerprintRef = useRef("");
  if (fingerprint) lastFingerprintRef.current = fingerprint;
  const lastPairPinRef = useRef<{ pin: string; expires_in_seconds: number } | null>(null);
  const pinOpen = Boolean(runtimeState === "running" && pairPin?.active && pairPin.pin);
  if (pinOpen && pairPin?.pin) {
    lastPairPinRef.current = { pin: pairPin.pin, expires_in_seconds: pairPin.expires_in_seconds };
  }
  const displayGeneratedToken = token.generatedToken || lastGeneratedTokenRef.current;
  const displayFingerprint = fingerprint || lastFingerprintRef.current;
  const displayPin = pinOpen && pairPin?.pin
    ? { pin: pairPin.pin, expires_in_seconds: pairPin.expires_in_seconds }
    : lastPairPinRef.current;
  const hasStoredDeletableToken = Boolean(token.tokenStatus?.stored_configured && !token.tokenStatus.environment_override);
  const showDisabledTokenControl = !effective.enabled && (hasStoredDeletableToken || Boolean(token.tokenMessage));
  const pairingToken = token.generatedToken || token.tokenInput.trim();
  const expanded = effective.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings lan-server-settings" aria-labelledby="connections-lan-server-title">
      <CollapsibleServerCardHeader
        icon={<Server size={18} />}
        titleId="connections-lan-server-title"
        title={t("settings.system.lanServer.title")}
        toggleTitle={t("settings.system.lanServer.enabled")}
        enabled={effective.enabled}
        toggleDisabled={token.tokenBusy}
        collapsed={collapsed}
        onToggleCollapse={onToggleCollapse}
        onEnabledChange={(enabled) => void handleEnabledChange(enabled)}
      />
      <SettingsDisclosure open={expanded}>
        {showRuntimeStatus && (
          <div className={`osc-connection ${connectionState}`} role="status" aria-live="polite">
            <span className="osc-connection-dot" aria-hidden="true" />
            <div>
              <strong>{t(`settings.system.lanServer.runtime.${runtimeState}`)}</strong>
              <p>{runtimeDetail}</p>
              <ErrorDetailDisclosure detail={rawRuntimeError} />
            </div>
            <code>{runtimeAddress}</code>
          </div>
        )}
        <div className="external-api-panel">
          <div className="external-api-address-row">
            <div className="external-api-address-grid">
              <label className="field">
                <span>{t("settings.system.lanServer.host")}</span>
                <input
                  key={effective.host}
                  defaultValue={effective.host}
                  spellCheck={false}
                  aria-invalid={Boolean(hostError)}
                  onChange={() => {
                    if (hostError) setHostError("");
                  }}
                  onBlur={(event) => {
                    const host = event.currentTarget.value.trim();
                    if (!host) {
                      event.currentTarget.value = effective.host;
                      setHostError(t("settings.system.lanServer.invalidHost"));
                      return;
                    }
                    event.currentTarget.value = host;
                    setHostError("");
                    if (host !== effective.host) onChange({ host });
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      event.currentTarget.blur();
                    }
                  }}
                />
                {hostError && <small className="error" role="alert">{hostError}</small>}
              </label>
              <label className="field">
                <span>{t("settings.system.lanServer.port")}</span>
                <input
                  type="text"
                  inputMode="numeric"
                  value={portText}
                  aria-invalid={Boolean(portError)}
                  onChange={(event) => setPortText(event.target.value.replace(/\D/g, "").slice(0, 5))}
                  onBlur={commitPort}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      event.currentTarget.blur();
                    }
                  }}
                />
                {portError && <small role="alert">{portError}</small>}
              </label>
            </div>
            <label className="field cloud-text-field">
              <span>{t("settings.system.lanServer.nodeName")}</span>
              <input
                key={effective.node_name}
                maxLength={64}
                defaultValue={effective.node_name}
                placeholder={t("settings.system.lanServer.defaultNodeName")}
                onBlur={(event) => {
                  const node_name = event.currentTarget.value.trim();
                  if (node_name !== effective.node_name) onChange({ node_name });
                }}
                onKeyDown={(event) => {
                  if (isImeComposingEvent(event)) return;
                  if (event.key === "Enter") {
                    event.preventDefault();
                    event.currentTarget.blur();
                  }
                }}
              />
            </label>
          </div>
          <PreferenceToggle
            title={t("settings.system.lanServer.mdnsEnabled")}
            description={t("settings.system.lanServer.mdnsEnabledDescription")}
            checked={effective.mdns_enabled}
            disabled={false}
            onChange={(mdns_enabled) => onChange({ mdns_enabled })}
          />
          <PreferenceToggle
            title={t("settings.system.lanServer.privateOnly")}
            description={t("settings.system.lanServer.privateOnlyDescription")}
            checked={effective.allow_private_networks_only}
            disabled={false}
            onChange={(allow_private_networks_only) => onChange({ allow_private_networks_only })}
          />
          <div className="external-api-token-section" role="group" aria-labelledby="lan-server-exports-title">
            <span className="external-api-token-title" id="lan-server-exports-title">
              <Layers size={15} aria-hidden="true" />
              <strong>{t("settings.system.lanServer.exportsTitle")}</strong>
            </span>
            <div className="api-profile-capability-list">
              {EXPORT_KEYS.map((key) => {
                const Icon = EXPORT_ICONS[key];
                const label = t(`settings.system.lanServer.exports.${key}`);
                const checked = effective.exports[key];
                return (
                  <div className="api-profile-capability-row" key={key}>
                    <span className="api-profile-capability-icon" aria-hidden="true">
                      <Icon size={17} />
                    </span>
                    <span className="api-profile-capability-copy">
                      <strong>{label}</strong>
                    </span>
                    <button
                      className="settings-switch-button api-profile-capability-switch"
                      type="button"
                      role="switch"
                      aria-checked={checked}
                      aria-label={label}
                      onClick={() => onChange({
                        exports: { ...effective.exports, [key]: !checked },
                      })}
                    >
                      <span className="switch-track" aria-hidden="true"><span /></span>
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
          <ServerTokenSection
            token={token}
            translationPrefix="settings.system.lanServer"
            confirmAction={confirmAction}
            deleteDisabled={effective.enabled}
            wrapGeneratedTokenInDisclosure
            displayedGeneratedToken={displayGeneratedToken}
            onCopyGeneratedToken={() => copyText(displayGeneratedToken, "settings.system.lanServer.copied", "token")}
            copyIcon={copiedKey === "token" ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
            inputAutoComplete="off"
            inputSpellCheck={false}
            configuredStatusText={effective.enabled ? t("settings.system.lanServer.tokenConfiguredEnabled") : undefined}
          />
          <SettingsDisclosure open={Boolean(fingerprint)}>
            <div className="external-api-token-section">
              <div className="external-api-token-row">
                <span className="external-api-token-copy">
                  <span className="external-api-token-title">
                    <ShieldCheck size={15} aria-hidden="true" />
                    <strong>{t("settings.system.lanServer.fingerprint")}</strong>
                  </span>
                </span>
                <div className="external-api-token-actions">
                  <button
                    className="secondary-button"
                    type="button"
                    disabled={pairPinBusy || runtimeState !== "running"}
                    onClick={() => void generatePairPin()}
                  >
                    <Hash size={14} aria-hidden="true" />
                    {t("settings.system.lanServer.generatePin")}
                  </button>
                  <button
                    className="secondary-button"
                    type="button"
                    onClick={() => void copyText(
                      buildPairingCode(primaryLanIp, effective.port, displayFingerprint, effective.node_name, pairingToken),
                      pairingToken
                        ? "settings.system.lanServer.pairingCodeCopied"
                        : "settings.system.lanServer.pairingCodeCopiedWithoutToken",
                      "pairing",
                      pairingToken ? 2500 : 6000,
                    )}
                  >
                    {copiedKey === "pairing" ? <Check size={14} aria-hidden="true" /> : <Link2 size={14} aria-hidden="true" />}
                    {t("settings.system.lanServer.copyPairingCode")}
                  </button>
                </div>
              </div>
              {pairPinError && (
                <InlineAlert tone="error" compact className="external-api-feedback is-error">
                  {pairPinError}
                </InlineAlert>
              )}
              <SettingsDisclosure open={pinOpen}>
                {displayPin && (
                  <div className="lan-pair-pin-box" role="status" aria-live="polite">
                    <div className="lan-pair-pin-copy">
                      <span className="lan-pair-pin-meta">
                        <strong>{t("settings.system.lanServer.pinTitle")}</strong>
                        <small>{t("settings.system.lanServer.pinExpires", { time: formatCountdown(displayPin.expires_in_seconds) })}</small>
                      </span>
                      <small>{t("settings.system.lanServer.pinHint")}</small>
                    </div>
                    <code key={displayPin.pin} className="lan-pair-pin-code">{`${displayPin.pin.slice(0, 3)} ${displayPin.pin.slice(3)}`}</code>
                    <div className="external-api-token-actions">
                      <button
                        className="secondary-button"
                        type="button"
                        onClick={() => void copyText(displayPin.pin, "settings.system.lanServer.pinCopied", "pin")}
                      >
                        {copiedKey === "pin" ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                        {t("settings.system.lanServer.copyPin")}
                      </button>
                      <button
                        className="secondary-button"
                        type="button"
                        disabled={pairPinBusy}
                        aria-label={t("settings.system.lanServer.cancelPin")}
                        onClick={() => void cancelPairPin()}
                      >
                        <X size={14} aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                )}
              </SettingsDisclosure>
              <div className="external-api-generated-token">
                <code>{displayFingerprint}</code>
                <button
                  className="secondary-button"
                  type="button"
                  onClick={() => void copyText(displayFingerprint, "settings.system.lanServer.copied", "fingerprint")}
                >
                  {copiedKey === "fingerprint" ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                  {t("settings.system.lanServer.copyFingerprint")}
                </button>
              </div>
              {runtimeStatus?.lan_addresses && runtimeStatus.lan_addresses.length > 0 && (
                <div className="field">
                  <span>{t("settings.system.lanServer.lanAddresses")}</span>
                  <div className="lan-server-addresses">
                    {runtimeStatus.lan_addresses.map((ip) => (
                      <code className="osc-address-value" key={ip}>{`https://${ip}:${effective.port}`}</code>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </SettingsDisclosure>
          {copyFeedback && (
            copyFeedbackError ? (
              <InlineAlert tone="error" compact className="external-api-feedback is-error">
                {copyFeedback}
              </InlineAlert>
            ) : (
              <p className="external-api-feedback" role="status" aria-live="polite">{copyFeedback}</p>
            )
          )}
        </div>
      </SettingsDisclosure>
      <SettingsDisclosure open={showDisabledTokenControl}>
        <div className="external-api-panel">
          <div className="external-api-token-section">
            {hasStoredDeletableToken && (
              <div className="external-api-token-row">
                <span className="external-api-token-copy">
                  <span className="external-api-token-title">
                    <KeyRound size={15} aria-hidden="true" />
                    <strong>{t("settings.system.lanServer.token")}</strong>
                  </span>
                  <small className={`external-api-token-status ${token.tokenState}`}>{token.tokenStatusMessage}</small>
                </span>
                <div className="external-api-token-actions">
                  <button
                    className="secondary-button external-api-delete-button"
                    type="button"
                    disabled={token.tokenBusy}
                    onClick={(event) => confirmAction.confirm({
                      anchor: event?.currentTarget,
                      title: t("settings.system.lanServer.deleteToken"),
                      message: t("settings.system.lanServer.deleteTokenConfirm"),
                      confirmLabel: t("settings.system.lanServer.deleteToken"),
                      icon: <Trash2 size={15} aria-hidden="true" />,
                      onConfirm: token.deleteToken,
                    })}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    {t("settings.system.lanServer.deleteToken")}
                  </button>
                </div>
              </div>
            )}
            {token.tokenMessage && (
              token.tokenMessageError ? (
                <InlineAlert tone="error" compact className="external-api-feedback is-error">
                  {token.tokenMessage}
                </InlineAlert>
              ) : (
                <p className="external-api-feedback" role="status" aria-live="polite">{token.tokenMessage}</p>
              )
            )}
          </div>
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

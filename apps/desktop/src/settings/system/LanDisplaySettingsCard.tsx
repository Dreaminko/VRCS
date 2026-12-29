import {
  Check,
  Copy,
  Info,
  Languages,
  Layers,
  Link2,
  MonitorSmartphone,
  RotateCcw,
  Send,
  ShieldCheck,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  subscribeCoreLanDisplayClientsUpdated,
  subscribeCoreStreamResync,
} from "../../core-client/useCoreEventStream";
import { integrationsApi } from "../../integrations/api";
import type {
  LanDisplayPermissionsSettings,
  LanDisplayRuntimeStatus,
  LanDisplaySettings,
} from "../../integrations/types";
import { localizedError } from "../../shared/app-utils";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { encodeQrSvgPath } from "../../shared/lib/qr-svg";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { NumericStepperInput, PreferenceToggle } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import type { SaveState } from "../settings-types";
import { CollapsibleServerCardHeader } from "./CollapsibleServerCardHeader";
import { deriveRuntimeState } from "./server-card-utils";

export const DEFAULT_LAN_DISPLAY_SETTINGS: LanDisplaySettings = {
  enabled: false,
  host: "0.0.0.0",
  port: 8770,
  require_auth: true,
  allow_private_networks_only: true,
  show_partials: true,
  show_translation_partials: true,
  include_speaker: true,
  include_microphone: true,
  include_chatbox: true,
  history_limit: 100,
  permissions: {
    allow_chatbox_send: true,
    allow_translation_control: true,
  },
};

const PERMISSION_ITEMS: readonly {
  key: keyof LanDisplayPermissionsSettings;
  titleKey: string;
  descKey: string;
  Icon: typeof Send;
}[] = [
  {
    key: "allow_chatbox_send",
    titleKey: "settings.system.lanDisplay.permissions.allow_chatbox_send",
    descKey: "settings.system.lanDisplay.permissions.allow_chatbox_send_desc",
    Icon: Send,
  },
  {
    key: "allow_translation_control",
    titleKey: "settings.system.lanDisplay.permissions.allow_translation_control",
    descKey: "settings.system.lanDisplay.permissions.allow_translation_control_desc",
    Icon: Languages,
  },
];

function formatUrlHost(host: string): string {
  return host.includes(":") && !host.startsWith("[") ? `[${host}]` : host;
}

export function LanDisplaySettingsCard({
  config,
  serverPort,
  externalApiEnabled,
  externalApiPort,
  mcpEnabled,
  mcpPort,
  lanServerEnabled,
  lanServerPort,
  saveState,
  collapsed = false,
  onToggleCollapse,
  onChange,
}: {
  config?: LanDisplaySettings;
  serverPort: number;
  externalApiEnabled: boolean;
  externalApiPort: number;
  mcpEnabled: boolean;
  mcpPort: number;
  lanServerEnabled: boolean;
  lanServerPort: number;
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<LanDisplaySettings>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const effective = config ?? DEFAULT_LAN_DISPLAY_SETTINGS;
  const [runtimeStatus, setRuntimeStatus] = useState<LanDisplayRuntimeStatus | null>(null);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [selectedIp, setSelectedIp] = useState<string>("");
  const [portText, setPortText] = useState(String(effective.port));
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");
  const [copiedKey, setCopiedKey] = useState<"url" | "pin" | null>(null);
  const [feedback, setFeedback] = useState("");
  const [feedbackError, setFeedbackError] = useState(false);
  const [resetBusy, setResetBusy] = useState(false);
  const copyTimerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const wsClientsSeqRef = useRef(0);
  const latestWsClientsRef = useRef(0);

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
    const seqAtStart = wsClientsSeqRef.current;
    void integrationsApi.lanDisplayRuntimeStatus().then(
      (status) => {
        if (!mountedRef.current) return;
        const nextStatus = status.state === "running" && wsClientsSeqRef.current > seqAtStart
          ? { ...status, connected_clients: latestWsClientsRef.current }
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

  useEffect(() => {
    refreshStatus();
  }, [refreshStatus]);

  useEffect(() => subscribeCoreLanDisplayClientsUpdated((connectedClients) => {
    wsClientsSeqRef.current += 1;
    latestWsClientsRef.current = connectedClients;
    setRuntimeStatus((current) => (
      current && current.state === "running"
        ? { ...current, connected_clients: connectedClients }
        : current
    ));
  }), []);

  useEffect(() => subscribeCoreStreamResync(() => {
    refreshStatus();
  }), [refreshStatus]);

  useEffect(() => {
    if (!effective.enabled || typeof document === "undefined") return;
    const onVisibilityChange = () => {
      if (!document.hidden) refreshStatus();
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => document.removeEventListener("visibilitychange", onVisibilityChange);
  }, [effective.enabled, refreshStatus]);

  useEffect(() => {
    if (saveState === "saved") {
      refreshStatus();
    }
  }, [saveState, refreshStatus]);

  const lanAddresses = runtimeStatus?.lan_addresses ?? [];
  const activeHost = useMemo(() => {
    if (selectedIp && lanAddresses.includes(selectedIp)) return selectedIp;
    if (lanAddresses.length > 0) return lanAddresses[0]!;
    if (effective.host === "0.0.0.0" || effective.host === "::") return "127.0.0.1";
    return effective.host;
  }, [selectedIp, lanAddresses, effective.host]);

  const baseUrl = `http://${formatUrlHost(activeHost)}:${effective.port}/`;
  const scanUrl = effective.require_auth && runtimeStatus?.qr_token
    ? `${baseUrl}#key=${encodeURIComponent(runtimeStatus.qr_token)}`
    : baseUrl;

  const qrData = useMemo(() => {
    try {
      return encodeQrSvgPath(scanUrl, 4);
    } catch {
      return null;
    }
  }, [scanUrl]);

  const showFeedback = (text: string, isError: boolean, key: "url" | "pin" | null = null) => {
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = null;
    }
    setFeedbackError(isError);
    setFeedback(text);
    setCopiedKey(key);
    copyTimerRef.current = window.setTimeout(() => {
      setCopiedKey(null);
      setFeedback("");
      setFeedbackError(false);
      copyTimerRef.current = null;
    }, 2600);
  };

  const copyText = async (value: string, labelKey: string, key: "url" | "pin") => {
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error("clipboard_unavailable");
      }
      await navigator.clipboard.writeText(value);
      if (!mountedRef.current) return;
      showFeedback(t(labelKey), false, key);
    } catch {
      if (!mountedRef.current) return;
      showFeedback(t("settings.system.lanDisplay.copyFailed"), true);
    }
  };

  const handleResetAuth = async () => {
    if (resetBusy) return;
    setResetBusy(true);
    try {
      const nextStatus = await integrationsApi.resetLanDisplayAuth();
      if (!mountedRef.current) return;
      setRuntimeStatus(nextStatus);
      setRuntimeStatusError(false);
      showFeedback(t("settings.system.lanDisplay.resetSuccess"), false);
    } catch {
      if (!mountedRef.current) return;
      showFeedback(t("settings.system.lanDisplay.resetFailed"), true);
    } finally {
      if (mountedRef.current) setResetBusy(false);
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
      || (lanServerEnabled && port === lanServerPort)
    ) {
      setPortError(t("settings.system.lanDisplay.portConflict"));
      return;
    }
    setPortError("");
    if (port !== effective.port) onChange({ port });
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
    ? t("settings.system.lanDisplay.statusLoadFailed")
    : runtimeState === "running"
      ? t("settings.system.lanDisplay.runtime.metrics", {
        count: runtimeStatus?.connected_clients ?? 0,
      })
      : runtimeState === "failed"
        ? rawRuntimeError
          ? localizedError(rawRuntimeError, t, "errors.lanDisplay.startFailed")
          : t("settings.system.lanDisplay.statusLoadFailed")
        : t("settings.system.lanDisplay.runtime.checkingDetail");
  const runtimeAddress = runtimeStatus?.address || `${formatUrlHost(effective.host)}:${effective.port}`;
  const accessPin = runtimeStatus?.access_pin ?? "";
  const permissionsLockedReadOnly = !effective.require_auth;
  const expanded = effective.enabled && !collapsed;

  return (
    <section
      className="connections-settings-group external-api-settings lan-display-settings"
      aria-labelledby="connections-lan-display-title"
    >
      <CollapsibleServerCardHeader
        icon={<MonitorSmartphone size={18} />}
        titleId="connections-lan-display-title"
        title={t("settings.system.lanDisplay.title")}
        toggleTitle={t("settings.system.lanDisplay.enabled")}
        enabled={effective.enabled}
        collapsed={collapsed}
        onToggleCollapse={onToggleCollapse}
        onEnabledChange={(enabled) => onChange({ enabled })}
      />
      <SettingsDisclosure open={expanded}>
        <div className={`osc-connection ${connectionState}`} role="status" aria-live="polite">
          <span className="osc-connection-dot" aria-hidden="true" />
          <div>
            <strong>{t(`settings.system.lanDisplay.runtime.${runtimeState}`)}</strong>
            <p>{runtimeDetail}</p>
            <ErrorDetailDisclosure detail={rawRuntimeError} />
          </div>
          <code>{runtimeAddress}</code>
        </div>

        <div className="external-api-panel">
          <SettingsDisclosure open={runtimeState === "running"}>
            <div className="lan-display-pairing-card">
              <div className="lan-display-qr-frame" aria-label={t("settings.system.lanDisplay.qrAlt")}>
                {qrData && (
                  <svg
                    viewBox={`0 0 ${qrData.size} ${qrData.size}`}
                    shapeRendering="crispEdges"
                    role="img"
                    aria-label={t("settings.system.lanDisplay.qrAlt")}
                  >
                    <path d={qrData.path} fill="currentColor" />
                  </svg>
                )}
              </div>
              <div className="lan-display-pairing-body">
                <div className="lan-display-pairing-header">
                  <strong>{t("settings.system.lanDisplay.scanTitle")}</strong>
                  <small>{t(effective.require_auth ? "settings.system.lanDisplay.scanHintAuth" : "settings.system.lanDisplay.scanHintOpen")}</small>
                </div>

                {lanAddresses.length > 1 && (
                  <div className="lan-display-nic-list" role="radiogroup" aria-label={t("settings.system.lanDisplay.selectAddress")}>
                    {lanAddresses.map((ip) => {
                      const active = ip === activeHost;
                      return (
                        <button
                          key={ip}
                          type="button"
                          role="radio"
                          aria-checked={active}
                          className={`lan-display-nic-pill${active ? " is-active" : ""}`}
                          onClick={() => setSelectedIp(ip)}
                        >
                          {ip}
                        </button>
                      );
                    })}
                  </div>
                )}

                <div className="external-api-generated-token lan-display-url-bar">
                  <code>{baseUrl.replace(/\/$/, "")}</code>
                  <button
                    className="secondary-button"
                    type="button"
                    onClick={() => void copyText(
                      scanUrl,
                      effective.require_auth
                        ? "settings.system.lanDisplay.pairingLinkCopied"
                        : "settings.system.lanDisplay.addressCopied",
                      "url",
                    )}
                  >
                    {copiedKey === "url" ? <Check size={14} aria-hidden="true" /> : <Link2 size={14} aria-hidden="true" />}
                    {t(effective.require_auth ? "settings.system.lanDisplay.copyPairingLink" : "settings.system.lanDisplay.copyAddress")}
                  </button>
                </div>

                {effective.require_auth && accessPin && (
                  <div className="lan-pair-pin-box lan-display-pin-row">
                    <div className="lan-pair-pin-copy">
                      <span className="lan-pair-pin-meta">
                        <strong>{t("settings.system.lanDisplay.pinTitle")}</strong>
                      </span>
                      <small>
                        {runtimeStatus?.environment_override
                          ? t("settings.system.lanDisplay.authEnvironment")
                          : t("settings.system.lanDisplay.pinHint")}
                      </small>
                    </div>
                    <code className="lan-pair-pin-code">{`${accessPin.slice(0, 3)} ${accessPin.slice(3)}`}</code>
                    <div className="external-api-token-actions">
                      <button
                        className="secondary-button"
                        type="button"
                        onClick={() => void copyText(accessPin, "settings.system.lanDisplay.pinCopied", "pin")}
                      >
                        {copiedKey === "pin" ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                        {t("settings.system.lanDisplay.copyPin")}
                      </button>
                      <button
                        className="secondary-button"
                        type="button"
                        disabled={resetBusy || Boolean(runtimeStatus?.environment_override)}
                        onClick={(event) => confirmAction.confirm({
                          anchor: event.currentTarget,
                          title: t("settings.system.lanDisplay.resetAuthTitle"),
                          message: t("settings.system.lanDisplay.resetAuthConfirm"),
                          confirmLabel: t("settings.system.lanDisplay.resetAuthButton"),
                          icon: <RotateCcw size={15} aria-hidden="true" />,
                          onConfirm: handleResetAuth,
                        })}
                      >
                        <RotateCcw size={14} aria-hidden="true" />
                        {t("settings.system.lanDisplay.resetAuthButton")}
                      </button>
                    </div>
                  </div>
                )}

                <p className="lan-display-firewall-note">
                  <Info size={13} aria-hidden="true" />
                  <span>{t("settings.system.lanDisplay.firewallHint")}</span>
                </p>

                {feedback && (
                  feedbackError ? (
                    <InlineAlert tone="error" compact className="external-api-feedback is-error">
                      {feedback}
                    </InlineAlert>
                  ) : (
                    <p className="external-api-feedback" role="status" aria-live="polite">{feedback}</p>
                  )
                )}
              </div>
            </div>
          </SettingsDisclosure>

          <div className="external-api-address-row">
            <div className="external-api-address-grid">
              <label className="field">
                <span>{t("settings.system.lanDisplay.host")}</span>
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
                      setHostError(t("settings.system.lanDisplay.invalidHost"));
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
              </label>
              <label className="field">
                <span>{t("settings.system.lanDisplay.port")}</span>
                <input
                  type="text"
                  inputMode="numeric"
                  value={portText}
                  aria-invalid={Boolean(portError)}
                  onChange={(event) => {
                    setPortText(event.target.value.replace(/\D/g, "").slice(0, 5));
                    if (portError) setPortError("");
                  }}
                  onBlur={commitPort}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      event.currentTarget.blur();
                    }
                  }}
                />
              </label>
            </div>
            {hostError && <small className="error" role="alert">{hostError}</small>}
            {portError && <small className="error" role="alert">{portError}</small>}
          </div>

          <div className="settings-toggle-list settings-toggle-grid">
            <PreferenceToggle
              title={t("settings.system.lanDisplay.requireAuth")}
              description={t("settings.system.lanDisplay.requireAuthDescription")}
              checked={effective.require_auth}
              disabled={false}
              onChange={(require_auth) => onChange({ require_auth })}
            />
            <PreferenceToggle
              title={t("settings.system.lanDisplay.privateOnly")}
              description={t("settings.system.lanDisplay.privateOnlyDescription")}
              checked={effective.allow_private_networks_only}
              disabled={false}
              onChange={(allow_private_networks_only) => onChange({ allow_private_networks_only })}
            />
          </div>

          <div className="external-api-token-section" role="group" aria-labelledby="lan-display-permissions-title">
            <span className="external-api-token-title" id="lan-display-permissions-title">
              <ShieldCheck size={15} aria-hidden="true" />
              <strong>{t("settings.system.lanDisplay.permissionsTitle")}</strong>
            </span>
            {permissionsLockedReadOnly && (
              <InlineAlert tone="info" compact>
                {t("settings.system.lanDisplay.readOnlyWithoutAuth")}
              </InlineAlert>
            )}
            <div className="api-profile-capability-list">
              {PERMISSION_ITEMS.map(({ key, titleKey, descKey, Icon }) => {
                const title = t(titleKey);
                const checked = !permissionsLockedReadOnly && effective.permissions[key];
                return (
                  <div
                    key={key}
                    className={`api-profile-capability-row${permissionsLockedReadOnly ? " is-disabled" : ""}`}
                    onClick={!permissionsLockedReadOnly ? (event) => {
                      if (event.target instanceof Element && event.target.closest("button")) return;
                      onChange({
                        permissions: { ...effective.permissions, [key]: !checked },
                      });
                    } : undefined}
                  >
                    <span className="api-profile-capability-icon" aria-hidden="true">
                      <Icon size={16} />
                    </span>
                    <span className="api-profile-capability-copy">
                      <strong>{title}</strong>
                      <small>{t(descKey)}</small>
                    </span>
                    <button
                      className="settings-switch-button api-profile-capability-switch"
                      type="button"
                      role="switch"
                      aria-checked={checked}
                      aria-label={title}
                      disabled={permissionsLockedReadOnly}
                      onClick={() => onChange({
                        permissions: { ...effective.permissions, [key]: !checked },
                      })}
                    >
                      <span className="switch-track" aria-hidden="true"><span /></span>
                    </button>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="external-api-token-section" role="group" aria-labelledby="lan-display-content-title">
            <span className="external-api-token-title" id="lan-display-content-title">
              <Layers size={15} aria-hidden="true" />
              <strong>{t("settings.system.lanDisplay.contentTitle")}</strong>
            </span>
            <div className="vr-overlay-toggle-columns">
              <fieldset className="vr-overlay-toggle-group">
                <legend>{t("settings.system.lanDisplay.sourcesGroup")}</legend>
                <PreferenceToggle
                  title={t("settings.system.lanDisplay.includeSpeaker")}
                  checked={effective.include_speaker}
                  disabled={false}
                  onChange={(include_speaker) => onChange({ include_speaker })}
                />
                <PreferenceToggle
                  title={t("settings.system.lanDisplay.includeMicrophone")}
                  checked={effective.include_microphone}
                  disabled={false}
                  onChange={(include_microphone) => onChange({ include_microphone })}
                />
                <PreferenceToggle
                  title={t("settings.system.lanDisplay.includeChatbox")}
                  checked={effective.include_chatbox}
                  disabled={false}
                  onChange={(include_chatbox) => onChange({ include_chatbox })}
                />
              </fieldset>
              <fieldset className="vr-overlay-toggle-group">
                <legend>{t("settings.system.lanDisplay.liveUpdatesGroup")}</legend>
                <PreferenceToggle
                  title={t("settings.system.lanDisplay.showPartials")}
                  checked={effective.show_partials}
                  disabled={false}
                  onChange={(show_partials) => onChange({ show_partials })}
                />
                <PreferenceToggle
                  title={t("settings.system.lanDisplay.showTranslationPartials")}
                  checked={effective.show_translation_partials}
                  disabled={false}
                  onChange={(show_translation_partials) => onChange({ show_translation_partials })}
                />
              </fieldset>
            </div>
            <div className="lan-display-history-bar">
              <strong>{t("settings.system.lanDisplay.historyLimit")}</strong>
              <NumericStepperInput
                label={t("settings.system.lanDisplay.historyLimit")}
                value={effective.history_limit}
                min={10}
                max={500}
                step={10}
                onChange={(history_limit) => onChange({ history_limit })}
              />
            </div>
          </div>
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

import { Copy, KeyRound, RefreshCw, Save, Server, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type {
  LanServerExportsSettings,
  LanServerRuntimeStatus,
  LanServerSettings,
} from "../../integrations/types";
import type { CredentialStatus } from "../../shared/protocol/credentials";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { PreferenceToggle } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import type { SaveState } from "../settings-types";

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

function createRandomToken(): string {
  return Array.from({ length: 2 }, () => crypto.randomUUID().replaceAll("-", "")).join("");
}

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
  saveState,
  onChange,
}: {
  config?: LanServerSettings;
  serverPort: number;
  externalApiEnabled: boolean;
  externalApiPort: number;
  mcpEnabled: boolean;
  mcpPort: number;
  saveState: SaveState;
  onChange: (patch: Partial<LanServerSettings>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const effective = config ?? DEFAULT_LAN_SERVER_SETTINGS;
  const [tokenStatus, setTokenStatus] = useState<CredentialStatus | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<LanServerRuntimeStatus | null>(null);
  const [tokenStatusError, setTokenStatusError] = useState(false);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [tokenMessage, setTokenMessage] = useState("");
  const [tokenMessageError, setTokenMessageError] = useState(false);
  const [generatedToken, setGeneratedToken] = useState("");
  const [tokenInput, setTokenInput] = useState("");
  const [portError, setPortError] = useState("");
  const [copyFeedback, setCopyFeedback] = useState("");

  const refreshStatus = () => {
    void integrationsApi.lanServerRuntimeStatus().then(
      (status) => {
        setRuntimeStatus(status);
        setRuntimeStatusError(false);
      },
      () => setRuntimeStatusError(true),
    );
  };

  useEffect(() => {
    let cancelled = false;
    void integrationsApi.lanServerTokenStatus().then(
      (status) => {
        if (!cancelled) {
          setTokenStatus(status);
          setTokenStatusError(false);
        }
      },
      () => { if (!cancelled) setTokenStatusError(true); },
    );
    void integrationsApi.lanServerRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        }
      },
      () => { if (!cancelled) setRuntimeStatusError(true); },
    );
    return () => { cancelled = true; };
  }, []);

  useEffect(() => {
    if (saveState === "saved") refreshStatus();
  }, [saveState]);

  const storeToken = async (token: string, reveal: boolean): Promise<boolean> => {
    if (!token.trim()) return false;
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.saveLanServerToken(token));
      refreshStatus();
      setGeneratedToken(reveal ? token : "");
      setTokenInput("");
      setTokenMessage(t("settings.system.lanServer.tokenSaved"));
      return true;
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.lanServer.tokenSaveFailed"));
      return false;
    } finally {
      setTokenBusy(false);
    }
  };

  const generateToken = async () => {
    await storeToken(createRandomToken(), true);
  };

  const requestGenerateToken = () => {
    if (tokenStatus?.stored_configured) {
      confirmAction.confirm({
        title: t("settings.system.lanServer.regenerateTokenTitle"),
        message: t("settings.system.lanServer.regenerateTokenConfirm"),
        confirmLabel: t("settings.system.lanServer.regenerateTokenConfirmButton"),
        icon: <RefreshCw size={15} aria-hidden="true" />,
        onConfirm: generateToken,
      });
      return;
    }
    void generateToken();
  };

  const ensureTokenConfigured = async (): Promise<boolean> => {
    let status = tokenStatus;
    if (status === null) {
      try {
        status = await integrationsApi.lanServerTokenStatus();
        setTokenStatus(status);
        setTokenStatusError(false);
      } catch {
        setTokenStatusError(true);
        setTokenMessageError(true);
        setTokenMessage(t("settings.system.lanServer.tokenLoadFailed"));
        return false;
      }
    }
    if (status.configured || status.environment_override) {
      return true;
    }
    const customToken = tokenInput.trim();
    return customToken
      ? storeToken(customToken, false)
      : storeToken(createRandomToken(), true);
  };

  const handleEnabledChange = async (enabled: boolean) => {
    if (enabled && !(await ensureTokenConfigured())) {
      return;
    }
    onChange({ enabled });
  };

  const deleteToken = async () => {
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.deleteLanServerToken());
      setGeneratedToken("");
      setTokenMessage(t("settings.system.lanServer.tokenDeleted"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.lanServer.tokenDeleteFailed"));
    } finally {
      setTokenBusy(false);
    }
  };

  const copyText = async (value: string, labelKey: string) => {
    try {
      await navigator.clipboard.writeText(value);
      setCopyFeedback(t(labelKey));
    } catch {
      setCopyFeedback("");
    }
  };

  const runtimeState = runtimeStatusError ? "failed" : runtimeStatus?.state ?? "checking";
  const connectionState = runtimeState === "running"
    ? "ready"
    : runtimeState === "failed"
      ? "error"
      : runtimeState === "checking"
        ? "checking"
        : "disabled";
  const runtimeDetail = runtimeStatusError
    ? t("settings.system.lanServer.statusLoadFailed")
    : runtimeState === "running"
      ? t("settings.system.lanServer.runtime.metrics", {
        requests: runtimeStatus?.active_requests ?? 0,
      })
      : runtimeState === "failed"
        ? runtimeStatus?.error || t("settings.system.lanServer.statusLoadFailed")
        : "";
  const primaryLanIp = runtimeStatus?.lan_addresses?.[0]
    ?? (effective.host === "0.0.0.0" || effective.host === "::" ? "127.0.0.1" : effective.host);
  const runtimeAddress = runtimeStatus?.address || `${effective.host}:${effective.port}`;
  const fingerprint = runtimeStatus?.cert_fingerprint ?? "";
  const tokenState = tokenStatusError
    ? "failed"
    : tokenStatus === null
      ? "checking"
      : tokenStatus.environment_override
        ? "environment"
        : tokenStatus.configured
          ? "configured"
          : "missing";
  const tokenStatusMessage = tokenStatusError
    ? t("settings.system.lanServer.tokenLoadFailed")
    : tokenStatus === null
      ? t("settings.system.lanServer.tokenChecking")
      : tokenStatus.environment_override
        ? t("settings.system.lanServer.tokenEnvironment")
        : tokenStatus.configured
          ? t("settings.system.lanServer.tokenConfigured")
          : t("settings.system.lanServer.tokenMissing");

  return (
    <section className="connections-settings-group external-api-settings lan-server-settings" aria-labelledby="connections-lan-server-title">
      <div className="section-heading connections-feature-heading">
        <div>
          <Server size={18} />
          <h3 id="connections-lan-server-title">{t("settings.system.lanServer.title")}</h3>
        </div>
        <PreferenceToggle
          title={t("settings.system.lanServer.enabled")}
          hideLabel
          checked={effective.enabled}
          disabled={tokenBusy}
          onChange={(enabled) => void handleEnabledChange(enabled)}
        />
      </div>
      <SettingsDisclosure open={effective.enabled}>
        <div className={`osc-connection ${connectionState}`} role="status" aria-live="polite">
          <span className="osc-connection-dot" aria-hidden="true" />
          <div>
            <strong>{t(`settings.system.lanServer.runtime.${runtimeState}`)}</strong>
            {runtimeDetail && <p>{runtimeDetail}</p>}
          </div>
          <code>{runtimeAddress}</code>
        </div>
      </SettingsDisclosure>
      <SettingsDisclosure open={effective.enabled || tokenMessageError}>
        <div className="external-api-panel">
          <div className="external-api-address-row">
            <div className="external-api-address-grid">
              <label className="field">
                <span>{t("settings.system.lanServer.host")}</span>
                <input
                  key={effective.host}
                  defaultValue={effective.host}
                  onBlur={(event) => {
                    const host = event.currentTarget.value.trim();
                    if (host && host !== effective.host) onChange({ host });
                  }}
                />
              </label>
              <label className="field">
                <span>{t("settings.system.lanServer.port")}</span>
                <input
                  key={effective.port}
                  type="number"
                  min={1}
                  max={65535}
                  defaultValue={effective.port}
                  onBlur={(event) => {
                    const port = Number.parseInt(event.currentTarget.value, 10);
                    if (!Number.isInteger(port) || port < 1 || port > 65535) {
                      setPortError(t("settings.osc.invalidPort"));
                      return;
                    }
                    if (
                      port === serverPort
                      || (externalApiEnabled && port === externalApiPort)
                      || (mcpEnabled && port === mcpPort)
                    ) {
                      setPortError(t("settings.system.lanServer.portConflict"));
                      return;
                    }
                    setPortError("");
                    if (port !== effective.port) onChange({ port });
                  }}
                />
              </label>
            </div>
            {portError && <small className="error">{portError}</small>}
          </div>
          <label className="field">
            <span>{t("settings.system.lanServer.nodeName")}</span>
            <input
              key={effective.node_name}
              maxLength={64}
              defaultValue={effective.node_name}
              placeholder="VRCS LAN Server"
              onBlur={(event) => {
                const node_name = event.currentTarget.value.trim();
                if (node_name !== effective.node_name) onChange({ node_name });
              }}
            />
          </label>
          <div className="settings-toggle-list">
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
            {EXPORT_KEYS.map((key) => (
              <PreferenceToggle
                key={key}
                title={t(`settings.system.lanServer.exports.${key}`)}
                checked={effective.exports[key]}
                disabled={false}
                onChange={(value) => onChange({
                  exports: { ...effective.exports, [key]: value },
                })}
              />
            ))}
          </div>
          <div className="external-api-token-section">
            <div className="external-api-token-row">
              <span className="external-api-token-copy">
                <span className="external-api-token-title"><KeyRound size={15} aria-hidden="true" /><strong>{t("settings.system.lanServer.token")}</strong></span>
                <small className={`external-api-token-status ${tokenState}`}>{tokenStatusMessage}</small>
              </span>
              <div className="external-api-token-actions">
                {tokenStatus?.stored_configured && (
                  <button
                    className="secondary-button external-api-delete-button"
                    type="button"
                    disabled={tokenBusy || tokenStatus.environment_override || effective.enabled}
                    onClick={() => confirmAction.confirm({
                      title: t("settings.system.lanServer.deleteToken"),
                      message: t("settings.system.lanServer.deleteTokenConfirm"),
                      confirmLabel: t("settings.system.lanServer.deleteToken"),
                      icon: <Trash2 size={15} aria-hidden="true" />,
                      onConfirm: deleteToken,
                    })}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    {t("settings.system.lanServer.deleteToken")}
                  </button>
                )}
                <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override} onClick={requestGenerateToken}>
                  <RefreshCw size={14} aria-hidden="true" />
                  {t("settings.system.lanServer.generateToken")}
                </button>
              </div>
            </div>
            <div className="external-api-token-input">
              <input
                type="password"
                value={tokenInput}
                placeholder={t("settings.system.lanServer.tokenInput")}
                aria-label={t("settings.system.lanServer.tokenInput")}
                disabled={tokenBusy || tokenStatus?.environment_override}
                onChange={(event) => setTokenInput(event.target.value)}
              />
              <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override || !tokenInput.trim()} onClick={() => void storeToken(tokenInput, false)}>
                <Save size={14} aria-hidden="true" />
                {t("settings.system.lanServer.saveToken")}
              </button>
            </div>
            {generatedToken && (
              <div className="external-api-generated-token">
                <code>{generatedToken}</code>
                <button className="secondary-button" type="button" onClick={() => void copyText(generatedToken, "settings.system.lanServer.copied")}>
                  <Copy size={14} aria-hidden="true" />
                  {t("settings.system.lanServer.copyToken")}
                </button>
              </div>
            )}
            {tokenMessage && (
              tokenMessageError ? (
                <InlineAlert tone="error" compact className="external-api-feedback is-error">
                  {tokenMessage}
                </InlineAlert>
              ) : (
                <p className="external-api-feedback" role="status" aria-live="polite">{tokenMessage}</p>
              )
            )}
          </div>
          {fingerprint && (
            <div className="external-api-token-section">
              <div className="external-api-token-row">
                <span className="external-api-token-copy">
                  <strong>{t("settings.system.lanServer.fingerprint")}</strong>
                  <small><code>{fingerprint}</code></small>
                </span>
                <div className="external-api-token-actions">
                  <button
                    className="secondary-button"
                    type="button"
                    onClick={() => void copyText(fingerprint, "settings.system.lanServer.copied")}
                  >
                    <Copy size={14} aria-hidden="true" />
                    {t("settings.system.lanServer.copyFingerprint")}
                  </button>
                  <button
                    className="secondary-button"
                    type="button"
                    onClick={() => void copyText(
                      buildPairingCode(primaryLanIp, effective.port, fingerprint, effective.node_name, generatedToken || tokenInput.trim()),
                      "settings.system.lanServer.pairingCodeCopied",
                    )}
                  >
                    <Copy size={14} aria-hidden="true" />
                    {t("settings.system.lanServer.copyPairingCode")}
                  </button>
                </div>
              </div>
              {runtimeStatus?.lan_addresses && runtimeStatus.lan_addresses.length > 0 && (
                <p className="external-api-feedback">
                  {t("settings.system.lanServer.lanAddresses")}: <code>{runtimeStatus.lan_addresses.map((ip) => `https://${ip}:${effective.port}`).join(", ")}</code>
                </p>
              )}
            </div>
          )}
          {copyFeedback && (
            <p className="external-api-feedback" role="status" aria-live="polite">{copyFeedback}</p>
          )}
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

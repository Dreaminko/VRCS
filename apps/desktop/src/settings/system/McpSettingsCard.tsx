import { Copy, KeyRound, Plug, RefreshCw, Save, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { McpPermissionsSettings, McpRuntimeStatus, McpSettings } from "../../integrations/types";
import type { CredentialStatus } from "../../shared/protocol/credentials";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { PreferenceToggle } from "../SettingsControls";
import { FeatureCollapseButton } from "../components/FeatureCollapseButton";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { shouldToggleHeadingCollapse } from "../connections-collapse";
import type { SaveState } from "../settings-types";

export const DEFAULT_MCP_SETTINGS: McpSettings = {
  enabled: false,
  host: "127.0.0.1",
  port: 8768,
  require_token: true,
  permissions: {
    allow_read: true,
    allow_learning_write: true,
    allow_chatbox_send: false,
    allow_runtime_control: false,
    allow_settings_write: false,
  },
};

function isLoopbackAddress(host: string): boolean {
  if (host.includes(":")) {
    if (!/^[\da-f:]+$/i.test(host)) return false;
    try {
      return new URL(`http://[${host}]/`).hostname === "[::1]";
    } catch {
      return false;
    }
  }
  const octets = host.split(".");
  return octets.length === 4 && octets[0] === "127"
    && octets.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255);
}

function buildClientSnippets(config: McpSettings, token: string): { http: string; stdio: string } {
  const tokenValue = token || "<YOUR_VRCS_MCP_TOKEN>";
  const host = config.host === "0.0.0.0" ? "127.0.0.1" : config.host === "::" ? "[::1]" : config.host.includes(":") && !config.host.startsWith("[") ? `[${config.host}]` : config.host;
  const httpConfig = {
    mcpServers: {
      vrcs: {
        url: `http://${host}:${config.port}/mcp`,
        ...(config.require_token ? { headers: { Authorization: `Bearer ${tokenValue}` } } : {}),
      },
    },
  };
  const stdioConfig = {
    mcpServers: {
      vrcs: {
        command: "vrcs-desktop",
        args: ["--mcp-stdio"],
        ...(config.require_token ? { env: { VRCS_MCP_TOKEN: tokenValue } } : {}),
      },
    },
  };
  return {
    http: JSON.stringify(httpConfig, null, 2),
    stdio: JSON.stringify(stdioConfig, null, 2),
  };
}

function createRandomToken(): string {
  return Array.from({ length: 2 }, () => crypto.randomUUID().replaceAll("-", "")).join("");
}

const PERMISSION_KEYS: readonly (keyof McpPermissionsSettings)[] = [
  "allow_read",
  "allow_learning_write",
  "allow_chatbox_send",
  "allow_runtime_control",
  "allow_settings_write",
];

export function McpSettingsCard({
  config,
  serverPort,
  externalApiEnabled,
  externalApiPort,
  saveState,
  collapsed = false,
  onToggleCollapse,
  onChange,
}: {
  config?: McpSettings;
  serverPort: number;
  externalApiEnabled: boolean;
  externalApiPort: number;
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<McpSettings>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const effective = config ?? DEFAULT_MCP_SETTINGS;
  const [tokenStatus, setTokenStatus] = useState<CredentialStatus | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<McpRuntimeStatus | null>(null);
  const [tokenStatusError, setTokenStatusError] = useState(false);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [tokenMessage, setTokenMessage] = useState("");
  const [tokenMessageError, setTokenMessageError] = useState(false);
  const [generatedToken, setGeneratedToken] = useState("");
  const [tokenInput, setTokenInput] = useState("");
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");
  const [snippetFeedback, setSnippetFeedback] = useState("");

  useEffect(() => {
    setHostError("");
  }, [effective.host]);

  useEffect(() => {
    let cancelled = false;
    void integrationsApi.mcpTokenStatus().then(
      (status) => {
        if (!cancelled) {
          setTokenStatus(status);
          setTokenStatusError(false);
        }
      },
      () => { if (!cancelled) setTokenStatusError(true); },
    );
    void integrationsApi.mcpRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        }
      },
      () => { if (!cancelled) setRuntimeStatusError(true); },
    );
    return () => { cancelled = true; };
  }, [t]);

  useEffect(() => {
    if (saveState !== "saved") return;
    let cancelled = false;
    void integrationsApi.mcpRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        }
      },
      () => { if (!cancelled) setRuntimeStatusError(true); },
    );
    return () => { cancelled = true; };
  }, [saveState]);

  const storeToken = async (token: string, reveal: boolean): Promise<boolean> => {
    if (!token.trim()) return false;
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.saveMcpToken(token));
      void integrationsApi.mcpRuntimeStatus().then(
        (status) => {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        },
        () => setRuntimeStatusError(true),
      );
      setGeneratedToken(reveal ? token : "");
      setTokenInput("");
      setTokenMessage(t("settings.system.mcp.tokenSaved"));
      return true;
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.mcp.tokenSaveFailed"));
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
        title: t("settings.system.mcp.regenerateTokenTitle"),
        message: t("settings.system.mcp.regenerateTokenConfirm"),
        confirmLabel: t("settings.system.mcp.regenerateTokenConfirmButton"),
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
        status = await integrationsApi.mcpTokenStatus();
        setTokenStatus(status);
        setTokenStatusError(false);
      } catch {
        setTokenStatusError(true);
        setTokenMessageError(true);
        setTokenMessage(t("settings.system.mcp.tokenLoadFailed"));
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
    if (enabled && effective.require_token && !(await ensureTokenConfigured())) {
      return;
    }
    onChange({ enabled });
  };

  const handleRequireTokenChange = async (require_token: boolean) => {
    if (require_token && effective.enabled && !(await ensureTokenConfigured())) {
      return;
    }
    onChange({ require_token });
  };

  const deleteToken = async () => {
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.deleteMcpToken());
      setGeneratedToken("");
      setTokenMessage(t("settings.system.mcp.tokenDeleted"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.mcp.tokenDeleteFailed"));
    } finally {
      setTokenBusy(false);
    }
  };

  const copyGeneratedToken = async () => {
    if (!generatedToken) return;
    try {
      await navigator.clipboard.writeText(generatedToken);
      setTokenMessageError(false);
      setTokenMessage(t("settings.system.mcp.tokenCopied"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.mcp.tokenCopyFailed"));
    }
  };

  const copySnippet = async (kind: "http" | "stdio") => {
    const snippets = buildClientSnippets(effective, generatedToken);
    try {
      await navigator.clipboard.writeText(snippets[kind]);
      setSnippetFeedback(t("settings.system.mcp.snippetCopied"));
    } catch {
      setSnippetFeedback("");
    }
  };

  const runtimeState = runtimeStatusError
    ? "failed"
    : effective.enabled && runtimeStatus?.state === "disabled"
      ? "checking"
      : runtimeStatus?.state ?? "checking";
  const connectionState = runtimeState === "running"
    ? "ready"
    : runtimeState === "failed"
      ? "error"
      : runtimeState === "checking"
        ? "checking"
        : "disabled";
  const runtimeTitle = t(`settings.system.mcp.runtime.${runtimeState}`);
  const rawRuntimeError = !runtimeStatusError && runtimeState === "failed"
    ? runtimeStatus?.error?.trim() ?? ""
    : "";
  const runtimeDetail = runtimeStatusError
    ? t("settings.system.mcp.statusLoadFailed")
    : runtimeState === "running"
      ? t("settings.system.mcp.runtime.metrics", {
        sessions: runtimeStatus?.active_sessions ?? 0,
        tools: runtimeStatus?.active_tools ?? 0,
      })
      : runtimeState === "failed"
        ? rawRuntimeError
          ? localizedError(rawRuntimeError, t, "errors.mcp.startFailed")
          : t("settings.system.mcp.statusLoadFailed")
        : "";
  const fallbackHost = effective.host.includes(":") && !effective.host.startsWith("[")
    ? `[${effective.host}]`
    : effective.host;
  const runtimeAddress = runtimeStatus?.address || `${fallbackHost}:${effective.port}`;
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
    ? t("settings.system.mcp.tokenLoadFailed")
    : tokenStatus === null
      ? t("settings.system.mcp.tokenChecking")
      : tokenStatus.environment_override
        ? t("settings.system.mcp.tokenEnvironment")
        : tokenStatus.configured
          ? t("settings.system.mcp.tokenConfigured")
          : t("settings.system.mcp.tokenMissing");

  const writeRiskEnabled = effective.permissions.allow_chatbox_send || effective.permissions.allow_settings_write;

  const showRuntimeStatus = effective.enabled || !tokenMessageError;
  const canCollapse = effective.enabled && Boolean(onToggleCollapse);
  const expanded = effective.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings mcp-settings" aria-labelledby="connections-mcp-title">
      <div
        className={`section-heading connections-feature-heading${canCollapse ? " is-collapsible" : ""}`}
        onClick={canCollapse ? (event) => {
          if (shouldToggleHeadingCollapse(event.target)) onToggleCollapse?.();
        } : undefined}
      >
        <div>
          <Plug size={18} />
          <h3 id="connections-mcp-title">{t("settings.system.mcp.title")}</h3>
        </div>
        <div className="connections-heading-actions">
          {canCollapse && onToggleCollapse && (
            <FeatureCollapseButton
              name={t("settings.system.mcp.title")}
              expanded={expanded}
              onToggle={onToggleCollapse}
            />
          )}
          <PreferenceToggle
            title={t("settings.system.mcp.enabled")}
            hideLabel
            checked={effective.enabled}
            disabled={tokenBusy}
            onChange={(enabled) => void handleEnabledChange(enabled)}
          />
        </div>
      </div>
      <SettingsDisclosure open={expanded || tokenMessageError}>
        {showRuntimeStatus && (
          <div className={`osc-connection ${connectionState}`} role="status" aria-live="polite">
            <span className="osc-connection-dot" aria-hidden="true" />
            <div>
              <strong>{runtimeTitle}</strong>
              {runtimeDetail && <p>{runtimeDetail}</p>}
              <ErrorDetailDisclosure detail={rawRuntimeError} />
            </div>
            <code>{runtimeAddress}</code>
          </div>
        )}
        <div className="external-api-panel">
          <div className="external-api-address-row">
            <div className="external-api-address-grid">
              <label className="field">
                <span>{t("settings.system.mcp.host")}</span>
                <input
                  key={effective.host}
                  defaultValue={effective.host}
                  aria-invalid={Boolean(hostError)}
                  onChange={() => {
                    if (hostError) setHostError("");
                  }}
                  onBlur={(event) => {
                    const host = event.currentTarget.value.trim();
                    if (!host) {
                      setHostError(t("settings.system.mcp.invalidHost"));
                      return;
                    }
                    setHostError("");
                    if (host === effective.host) return;
                    const loopback = isLoopbackAddress(host);
                    onChange({ host, require_token: loopback ? effective.require_token : true });
                  }}
                />
              </label>
              <label className="field">
                <span>{t("settings.system.mcp.port")}</span>
                <input
                  key={effective.port}
                  type="number"
                  min={1}
                  max={65535}
                  defaultValue={effective.port}
                  aria-invalid={Boolean(portError)}
                  onChange={() => {
                    if (portError) setPortError("");
                  }}
                  onBlur={(event) => {
                    const port = Number.parseInt(event.currentTarget.value, 10);
                    if (!Number.isInteger(port) || port < 1 || port > 65535) {
                      setPortError(t("settings.osc.invalidPort"));
                      return;
                    }
                    if (port === serverPort || (externalApiEnabled && port === externalApiPort)) {
                      setPortError(t("settings.system.mcp.portConflict"));
                      return;
                    }
                    setPortError("");
                    if (port !== effective.port) onChange({ port });
                  }}
                />
              </label>
            </div>
            {hostError && <small className="error" role="alert">{hostError}</small>}
            {portError && <small className="error" role="alert">{portError}</small>}
          </div>
          <PreferenceToggle
            title={t("settings.system.mcp.requireToken")}
            checked={effective.require_token}
            disabled={tokenBusy || !isLoopbackAddress(effective.host)}
            onChange={(require_token) => void handleRequireTokenChange(require_token)}
          />
          <div className="external-api-token-section">
            <div className="external-api-token-row">
              <span className="external-api-token-copy">
                <span className="external-api-token-title"><KeyRound size={15} aria-hidden="true" /><strong>{t("settings.system.mcp.token")}</strong></span>
                <small className={`external-api-token-status ${tokenState}`}>{tokenStatusMessage}</small>
              </span>
              <div className="external-api-token-actions">
                {tokenStatus?.stored_configured && (
                  <button
                    className="secondary-button external-api-delete-button"
                    type="button"
                    disabled={tokenBusy || tokenStatus.environment_override}
                    onClick={() => confirmAction.confirm({
                      title: t("settings.system.mcp.deleteToken"),
                      message: t("settings.system.mcp.deleteTokenConfirm"),
                      confirmLabel: t("settings.system.mcp.deleteToken"),
                      icon: <Trash2 size={15} aria-hidden="true" />,
                      onConfirm: deleteToken,
                    })}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    {t("settings.system.mcp.deleteToken")}
                  </button>
                )}
                <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override} onClick={requestGenerateToken}>
                  <RefreshCw size={14} aria-hidden="true" />
                  {t("settings.system.mcp.generateToken")}
                </button>
              </div>
            </div>
            <div className="external-api-token-input">
              <input
                type="password"
                value={tokenInput}
                placeholder={t("settings.system.mcp.tokenInput")}
                aria-label={t("settings.system.mcp.tokenInput")}
                disabled={tokenBusy || tokenStatus?.environment_override}
                onChange={(event) => setTokenInput(event.currentTarget.value)}
              />
              <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override || !tokenInput.trim()} onClick={() => void storeToken(tokenInput, false)}>
                <Save size={14} aria-hidden="true" />
                {t("settings.system.mcp.saveToken")}
              </button>
            </div>
            {generatedToken && (
              <div className="external-api-generated-token">
                <code>{generatedToken}</code>
                <button className="secondary-button" type="button" onClick={() => void copyGeneratedToken()}>
                  <Copy size={14} aria-hidden="true" />
                  {t("settings.system.mcp.copyToken")}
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
          <div className="settings-toggle-list">
            {PERMISSION_KEYS.map((key) => (
              <PreferenceToggle
                key={key}
                title={t(`settings.system.mcp.permissions.${key}.title`)}
                description={t(`settings.system.mcp.permissions.${key}.description`)}
                checked={effective.permissions[key]}
                disabled={false}
                onChange={(value) => onChange({
                  permissions: { ...effective.permissions, [key]: value },
                })}
              />
            ))}
          </div>
          {writeRiskEnabled && (
            <InlineAlert tone="warning" compact>
              {t("settings.system.mcp.writeRiskWarning")}
            </InlineAlert>
          )}
          <div className="external-api-token-actions">
            <button className="secondary-button" type="button" onClick={() => void copySnippet("http")}>
              <Copy size={14} aria-hidden="true" />
              {t("settings.system.mcp.copyHttpSnippet")}
            </button>
            <button className="secondary-button" type="button" onClick={() => void copySnippet("stdio")}>
              <Copy size={14} aria-hidden="true" />
              {t("settings.system.mcp.copyStdioSnippet")}
            </button>
          </div>
          {snippetFeedback && (
            <p className="external-api-feedback" role="status" aria-live="polite">{snippetFeedback}</p>
          )}
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

import { Copy, Plug } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { McpPermissionsSettings, McpRuntimeStatus, McpSettings } from "../../integrations/types";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { PreferenceToggle } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import type { SaveState } from "../settings-types";
import { CollapsibleServerCardHeader } from "./CollapsibleServerCardHeader";
import { ServerTokenSection } from "./ServerTokenSection";
import { deriveRuntimeState, isLoopbackAddress } from "./server-card-utils";
import { useServerToken } from "./useServerToken";

export const DEFAULT_MCP_SETTINGS: McpSettings = {
  enabled: false,
  host: "127.0.0.1",
  port: 8768,
  require_token: true,
  permissions: {
    allow_read: true,
    allow_learning_write: true,
    allow_automation_write: false,
    allow_chatbox_send: false,
    allow_runtime_control: false,
    allow_settings_write: false,
  },
};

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

const PERMISSION_KEYS: readonly (keyof McpPermissionsSettings)[] = [
  "allow_read",
  "allow_learning_write",
  "allow_automation_write",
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
  const [runtimeStatus, setRuntimeStatus] = useState<McpRuntimeStatus | null>(null);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");
  const [recoveryOpen, setRecoveryOpen] = useState(false);
  const [snippetFeedback, setSnippetFeedback] = useState("");
  const [snippetFeedbackError, setSnippetFeedbackError] = useState(false);

  const refreshRuntimeStatus = () => {
    void integrationsApi.mcpRuntimeStatus().then(
      (status) => {
        setRuntimeStatus(status);
        setRuntimeStatusError(false);
      },
      () => setRuntimeStatusError(true),
    );
  };

  const token = useServerToken({
    loadStatus: integrationsApi.mcpTokenStatus,
    saveToken: integrationsApi.saveMcpToken,
    deleteToken: integrationsApi.deleteMcpToken,
    translationPrefix: "settings.system.mcp",
    confirmAction,
    onTokenSaved: refreshRuntimeStatus,
    onTokenDeleted: refreshRuntimeStatus,
  });

  useEffect(() => {
    if (effective.enabled) setRecoveryOpen(false);
  }, [effective.enabled]);

  useEffect(() => {
    setHostError("");
  }, [effective.host]);

  useEffect(() => {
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

  const handleEnabledChange = async (enabled: boolean) => {
    if (enabled && effective.require_token && !(await token.ensureTokenConfigured())) {
      setRecoveryOpen(true);
      return;
    }
    setRecoveryOpen(false);
    onChange({ enabled });
  };

  const handleRequireTokenChange = async (require_token: boolean) => {
    if (require_token && effective.enabled && !(await token.ensureTokenConfigured())) {
      return;
    }
    onChange({ require_token });
  };

  const copySnippet = async (kind: "http" | "stdio") => {
    const snippets = buildClientSnippets(effective, token.generatedToken);
    try {
      await navigator.clipboard.writeText(snippets[kind]);
      setSnippetFeedbackError(false);
      setSnippetFeedback(t("settings.system.mcp.snippetCopied"));
    } catch {
      setSnippetFeedbackError(true);
      setSnippetFeedback(t("settings.system.mcp.snippetCopyFailed"));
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

  const writeRiskEnabled =
    effective.permissions.allow_automation_write
    || effective.permissions.allow_chatbox_send
    || effective.permissions.allow_settings_write;

  const isRecoveryOpen = !effective.enabled && (
    recoveryOpen
    || token.tokenMessageError
    || Boolean(token.generatedToken)
    || Boolean(token.tokenMessage)
  );
  const showRuntimeStatus = effective.enabled || !isRecoveryOpen;
  const expanded = effective.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings mcp-settings" aria-labelledby="connections-mcp-title">
      <CollapsibleServerCardHeader
        icon={<Plug size={18} />}
        titleId="connections-mcp-title"
        title={t("settings.system.mcp.title")}
        toggleTitle={t("settings.system.mcp.enabled")}
        enabled={effective.enabled}
        toggleDisabled={token.tokenBusy}
        collapsed={collapsed}
        onToggleCollapse={onToggleCollapse}
        onEnabledChange={(enabled) => void handleEnabledChange(enabled)}
      />
      <SettingsDisclosure open={expanded || isRecoveryOpen}>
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
            disabled={token.tokenBusy || !isLoopbackAddress(effective.host)}
            onChange={(require_token) => void handleRequireTokenChange(require_token)}
          />
          <ServerTokenSection
            token={token}
            translationPrefix="settings.system.mcp"
            confirmAction={confirmAction}
          />
          <div className="settings-toggle-list">
            {PERMISSION_KEYS.map((key) => (
              <PreferenceToggle
                key={key}
                title={t(`settings.system.mcp.permissions.${key}.title`)}
                description={t(`settings.system.mcp.permissions.${key}.description`)}
                checked={Boolean(effective.permissions[key])}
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
            snippetFeedbackError ? (
              <InlineAlert tone="error" compact className="external-api-feedback is-error">
                {snippetFeedback}
              </InlineAlert>
            ) : (
              <p className="external-api-feedback" role="status" aria-live="polite">{snippetFeedback}</p>
            )
          )}
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

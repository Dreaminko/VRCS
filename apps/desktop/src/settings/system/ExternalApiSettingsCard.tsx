import { Copy, KeyRound, RefreshCw, Save, Trash2, Webhook } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { ExternalApiRuntimeStatus } from "../../integrations/types";
import type { Settings } from "../types";
import type { CredentialStatus } from "../../shared/protocol/credentials";
import type { SaveState } from "../settings-types";
import { PreferenceToggle } from "../SettingsControls";
import { FeatureCollapseButton } from "../components/FeatureCollapseButton";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { shouldToggleHeadingCollapse } from "../connections-collapse";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";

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

export function ExternalApiSettingsCard({ config, saveState, collapsed = false, onToggleCollapse, onChange }: {
  config: Settings["external_api"];
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<Settings["external_api"]>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const [tokenStatus, setTokenStatus] = useState<CredentialStatus | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<ExternalApiRuntimeStatus | null>(null);
  const [tokenStatusError, setTokenStatusError] = useState(false);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [tokenMessage, setTokenMessage] = useState("");
  const [tokenMessageError, setTokenMessageError] = useState(false);
  const [generatedToken, setGeneratedToken] = useState("");
  const [tokenInput, setTokenInput] = useState("");
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");

  useEffect(() => {
    setHostError("");
  }, [config.host]);

  useEffect(() => {
    setPortError("");
  }, [config.port]);

  useEffect(() => {
    let cancelled = false;
    void integrationsApi.externalApiTokenStatus().then(
      (status) => {
        if (!cancelled) {
          setTokenStatus(status);
          setTokenStatusError(false);
        }
      },
      () => {
        if (!cancelled) setTokenStatusError(true);
      },
    );
    void integrationsApi.externalApiRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        }
      },
      () => {
        if (!cancelled) setRuntimeStatusError(true);
      },
    );
    return () => { cancelled = true; };
  }, [t]);

  useEffect(() => {
    if (saveState !== "saved") return;
    let cancelled = false;
    void integrationsApi.externalApiRuntimeStatus().then(
      (status) => {
        if (!cancelled) {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        }
      },
      () => {
        if (!cancelled) setRuntimeStatusError(true);
      },
    );
    return () => { cancelled = true; };
  }, [saveState]);

  const storeToken = async (token: string, reveal: boolean) => {
    if (!token.trim()) return;
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.saveExternalApiToken(token));
      void integrationsApi.externalApiRuntimeStatus().then(
        (status) => {
          setRuntimeStatus(status);
          setRuntimeStatusError(false);
        },
        () => setRuntimeStatusError(true),
      );
      setGeneratedToken(reveal ? token : "");
      setTokenInput("");
      setTokenMessage(t("settings.system.externalApi.tokenSaved"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.externalApi.tokenSaveFailed"));
    } finally {
      setTokenBusy(false);
    }
  };
  const generateToken = () => {
    const token = Array.from({ length: 2 }, () => crypto.randomUUID().replaceAll("-", "")).join("");
    return storeToken(token, true);
  };
  const requestGenerateToken = () => {
    if (tokenStatus?.stored_configured) {
      confirmAction.confirm({
        title: t("settings.system.externalApi.regenerateTokenTitle"),
        message: t("settings.system.externalApi.regenerateTokenConfirm"),
        confirmLabel: t("settings.system.externalApi.regenerateTokenConfirmButton"),
        icon: <RefreshCw size={15} aria-hidden="true" />,
        onConfirm: generateToken,
      });
      return;
    }
    void generateToken();
  };
  const deleteToken = async () => {
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.deleteExternalApiToken());
      setGeneratedToken("");
      setTokenMessage(t("settings.system.externalApi.tokenDeleted"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.externalApi.tokenDeleteFailed"));
    } finally {
      setTokenBusy(false);
    }
  };
  const copyGeneratedToken = async () => {
    if (!generatedToken) return;
    try {
      await navigator.clipboard.writeText(generatedToken);
      setTokenMessageError(false);
      setTokenMessage(t("settings.system.externalApi.tokenCopied"));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.system.externalApi.tokenCopyFailed"));
    }
  };

  const runtimeState = runtimeStatusError
    ? "failed"
    : config.enabled && runtimeStatus?.state === "disabled"
      ? "checking"
      : runtimeStatus?.state ?? "checking";
  const rawRuntimeError = !runtimeStatusError && runtimeState === "failed"
    ? runtimeStatus?.error?.trim() ?? ""
    : "";
  const runtimeMessage = runtimeStatusError
    ? t("settings.system.externalApi.statusLoadFailed")
    : t(`settings.system.externalApi.runtime.${runtimeState}`, {
      address: runtimeStatus?.address ?? "",
    });
  const runtimeErrorDetail = rawRuntimeError
    ? localizedError(rawRuntimeError, t, "errors.externalApi.startFailed")
    : "";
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
    ? t("settings.system.externalApi.tokenLoadFailed")
    : tokenStatus === null
      ? t("settings.system.externalApi.tokenChecking")
      : tokenStatus.environment_override
        ? t("settings.system.externalApi.tokenEnvironment")
        : tokenStatus.configured
          ? t("settings.system.externalApi.tokenConfigured")
          : t("settings.system.externalApi.tokenMissing");

  const canCollapse = config.enabled && Boolean(onToggleCollapse);
  const expanded = config.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings" aria-labelledby="connections-external-api-title">
      <div
        className={`section-heading connections-feature-heading${canCollapse ? " is-collapsible" : ""}`}
        onClick={canCollapse ? (event) => {
          if (shouldToggleHeadingCollapse(event.target)) onToggleCollapse?.();
        } : undefined}
      >
        <div>
          <Webhook size={18} />
          <h3 id="connections-external-api-title">{t("settings.system.externalApi.title")}</h3>
        </div>
        <div className="connections-heading-actions">
          {canCollapse && onToggleCollapse && (
            <FeatureCollapseButton
              name={t("settings.system.externalApi.title")}
              expanded={expanded}
              onToggle={onToggleCollapse}
            />
          )}
          <PreferenceToggle title={t("settings.system.externalApi.enabled")} hideLabel checked={config.enabled}
            disabled={false} onChange={(enabled) => onChange({ enabled })} />
        </div>
      </div>
      <SettingsDisclosure open={expanded}>
        <div className={`external-api-runtime-status ${runtimeState}`} role="status" aria-live="polite">
          <span className="external-api-status-dot" aria-hidden="true" />
          <div className="external-api-runtime-copy">
            {runtimeState === "failed" ? <strong>{runtimeMessage}</strong> : <span>{runtimeMessage}</span>}
            {runtimeErrorDetail && <small>{runtimeErrorDetail}</small>}
            <ErrorDetailDisclosure detail={rawRuntimeError} />
          </div>
        </div>
        <div className="external-api-panel">
          <div className="external-api-address-row">
            <div className="external-api-address-grid">
              <label className="field">
                <span>{t("settings.system.externalApi.host")}</span>
                <input
                  key={config.host}
                  defaultValue={config.host}
                  aria-invalid={Boolean(hostError)}
                  onChange={() => {
                    if (hostError) setHostError("");
                  }}
                  onBlur={(event) => {
                    const host = event.currentTarget.value.trim();
                    if (!host) {
                      setHostError(t("settings.system.externalApi.invalidHost"));
                      return;
                    }
                    setHostError("");
                    if (host === config.host) return;
                    const loopback = isLoopbackAddress(host);
                    onChange({ host, require_token: loopback ? config.require_token : true });
                  }}
                />
              </label>
              <label className="field">
                <span>{t("settings.system.externalApi.port")}</span>
                <input
                  key={config.port}
                  type="number"
                  min={1}
                  max={65535}
                  defaultValue={config.port}
                  aria-invalid={Boolean(portError)}
                  onChange={() => {
                    if (portError) setPortError("");
                  }}
                  onBlur={(event) => {
                    const raw = event.currentTarget.value.trim();
                    const port = Number(raw);
                    if (!raw || !Number.isInteger(port) || port < 1 || port > 65535) {
                      setPortError(t("settings.osc.invalidPort"));
                      return;
                    }
                    setPortError("");
                    if (port !== config.port) onChange({ port });
                  }}
                />
              </label>
            </div>
            {hostError && <small className="error" role="alert">{hostError}</small>}
            {portError && <small className="error" role="alert">{portError}</small>}
          </div>
          <PreferenceToggle
            title={t("settings.system.externalApi.requireToken")}
            checked={config.require_token}
            disabled={!isLoopbackAddress(config.host)}
            onChange={(require_token) => onChange({ require_token })}
          />
          <div className="external-api-token-section">
            <div className="external-api-token-row">
              <span className="external-api-token-copy">
                <span className="external-api-token-title"><KeyRound size={15} aria-hidden="true" /><strong>{t("settings.system.externalApi.token")}</strong></span>
                <small className={`external-api-token-status ${tokenState}`}>{tokenStatusMessage}</small>
              </span>
              <div className="external-api-token-actions">
                {tokenStatus?.stored_configured && (
                  <button
                    className="secondary-button external-api-delete-button"
                    type="button"
                    disabled={tokenBusy || tokenStatus.environment_override}
                    onClick={() => confirmAction.confirm({
                      title: t("settings.system.externalApi.deleteToken"),
                      message: t("settings.system.externalApi.deleteTokenConfirm"),
                      confirmLabel: t("settings.system.externalApi.deleteToken"),
                      icon: <Trash2 size={15} aria-hidden="true" />,
                      onConfirm: deleteToken,
                    })}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    {t("settings.system.externalApi.deleteToken")}
                  </button>
                )}
                <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override} onClick={requestGenerateToken}>
                  <RefreshCw size={14} aria-hidden="true" />
                  {t("settings.system.externalApi.generateToken")}
                </button>
              </div>
            </div>
            <div className="external-api-token-input">
              <input
                type="password"
                value={tokenInput}
                placeholder={t("settings.system.externalApi.tokenInput")}
                aria-label={t("settings.system.externalApi.tokenInput")}
                disabled={tokenBusy || tokenStatus?.environment_override}
                onChange={(event) => setTokenInput(event.currentTarget.value)}
              />
              <button className="secondary-button" type="button" disabled={tokenBusy || tokenStatus?.environment_override || !tokenInput.trim()} onClick={() => void storeToken(tokenInput, false)}>
                <Save size={14} aria-hidden="true" />
                {t("settings.system.externalApi.saveToken")}
              </button>
            </div>
            {generatedToken && (
              <div className="external-api-generated-token">
                <code>{generatedToken}</code>
                <button className="secondary-button" type="button" onClick={() => void copyGeneratedToken()}>
                  <Copy size={14} aria-hidden="true" />
                  {t("settings.system.externalApi.copyToken")}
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
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

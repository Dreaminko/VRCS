import { invoke, isTauri } from "@tauri-apps/api/core";
import { ExternalLink, KeyRound, RadioTower, RefreshCw, Save, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { VrcxRuntimeStatus } from "../../integrations/types";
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

export function VrcxIntegrationSettingsCard({ config, saveState, collapsed = false, onToggleCollapse, onChange }: {
  config: Settings["vrcx"];
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<Settings["vrcx"]>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const [tokenStatus, setTokenStatus] = useState<CredentialStatus | null>(null);
  const [runtimeStatus, setRuntimeStatus] = useState<VrcxRuntimeStatus | null>(null);
  const [tokenStatusError, setTokenStatusError] = useState(false);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [testing, setTesting] = useState(false);
  const [tokenInput, setTokenInput] = useState("");
  const [tokenMessage, setTokenMessage] = useState("");
  const [tokenMessageError, setTokenMessageError] = useState(false);
  const [testMessage, setTestMessage] = useState("");
  const [testFailed, setTestFailed] = useState(false);
  const [portText, setPortText] = useState(String(config.port));
  const [portError, setPortError] = useState("");
  const runtimeStatusRequestRef = useRef<Promise<VrcxRuntimeStatus> | null>(null);

  const loadRuntimeStatus = useCallback(() => {
    if (runtimeStatusRequestRef.current === null) {
      runtimeStatusRequestRef.current = integrationsApi.vrcxRuntimeStatus().finally(() => {
        runtimeStatusRequestRef.current = null;
      });
    }
    return runtimeStatusRequestRef.current;
  }, []);

  useEffect(() => setPortText(String(config.port)), [config.port]);

  useEffect(() => {
    let cancelled = false;
    void integrationsApi.vrcxTokenStatus().then(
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
    void loadRuntimeStatus().then(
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
  }, [loadRuntimeStatus]);

  useEffect(() => {
    if (saveState !== "saved") return;
    let cancelled = false;
    void loadRuntimeStatus().then(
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
  }, [loadRuntimeStatus, saveState]);

  useEffect(() => {
    if (!config.enabled) return;
    let cancelled = false;
    let inFlight = false;
    let timer: number | null = null;
    const isHidden = () => typeof document !== "undefined" && document.hidden;
    const clearTimer = () => {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
    };
    const scheduleNext = () => {
      if (!cancelled && !isHidden()) {
        timer = window.setTimeout(() => void poll(), 3_000);
      }
    };
    const poll = async () => {
      if (cancelled || inFlight || isHidden()) return;
      inFlight = true;
      clearTimer();
      try {
        const status = await loadRuntimeStatus();
        if (cancelled) return;
        setRuntimeStatus(status);
        setRuntimeStatusError(false);
      } catch {
        if (cancelled) return;
        setRuntimeStatusError(true);
      } finally {
        inFlight = false;
      }
      scheduleNext();
    };
    const onVisibilityChange = () => {
      if (cancelled) return;
      if (isHidden()) {
        clearTimer();
      } else {
        void poll();
      }
    };
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibilityChange);
    }
    scheduleNext();
    return () => {
      cancelled = true;
      clearTimer();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
    };
  }, [config.enabled, loadRuntimeStatus]);

  const refreshRuntimeStatus = () => {
    void loadRuntimeStatus().then(
      (status) => {
        setRuntimeStatus(status);
        setRuntimeStatusError(false);
      },
      () => setRuntimeStatusError(true),
    );
  };

  const openRepository = (event: MouseEvent<HTMLAnchorElement>) => {
    if (!isTauri()) return;
    event.preventDefault();
    void invoke("open_vrcx_repository").catch((error) => {
      console.error("Failed to open VRCX-0 repository", error);
    });
  };

  const commitPort = () => {
    const port = Number(portText);
    if (!Number.isInteger(port) || port < 1 || port > 65_535) {
      setPortError(t("settings.vrcx.invalidPort"));
      return;
    }
    setPortError("");
    if (port !== config.port) onChange({ port });
  };

  const saveToken = async () => {
    const token = tokenInput.trim();
    if (!token) return;
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.saveVrcxToken(token));
      setTokenStatusError(false);
      setTokenInput("");
      setTokenMessage(t("settings.vrcx.tokenSaved"));
      refreshRuntimeStatus();
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.vrcx.tokenSaveFailed"));
    } finally {
      setTokenBusy(false);
    }
  };

  const deleteToken = async () => {
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await integrationsApi.deleteVrcxToken());
      setTokenStatusError(false);
      setTokenMessage(t("settings.vrcx.tokenDeleted"));
      refreshRuntimeStatus();
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t("settings.vrcx.tokenDeleteFailed"));
    } finally {
      setTokenBusy(false);
    }
  };

  const testConnection = async () => {
    setTesting(true);
    setTestMessage("");
    setTestFailed(false);
    try {
      setRuntimeStatus(await integrationsApi.testVrcx());
      setRuntimeStatusError(false);
    } catch {
      setTestFailed(true);
      setTestMessage(t("settings.vrcx.testFailed"));
    } finally {
      setTesting(false);
    }
  };

  const runtimeState = runtimeStatusError
    ? "load_failed"
    : config.enabled && runtimeStatus?.state === "disabled"
      ? "checking"
      : runtimeStatus?.state ?? "checking";
  const runtimeClass = runtimeState === "connected"
    ? "running"
    : testFailed || runtimeState === "error" || runtimeState === "load_failed"
      ? "failed"
      : runtimeState === "connecting" || runtimeState === "checking"
        ? "checking"
        : runtimeState;
  const rawRuntimeError = !runtimeStatusError && runtimeStatus?.state === "error"
    ? runtimeStatus.error?.trim() ?? ""
    : "";
  const runtimeDetail = runtimeStatus?.state === "connected"
    ? runtimeStatus.world_name
      ? t("settings.vrcx.worldSummary", { world: runtimeStatus.world_name, count: runtimeStatus.member_count })
      : t("settings.vrcx.noWorldSummary", { count: runtimeStatus.member_count })
    : rawRuntimeError
      ? localizedError(rawRuntimeError, t, "errors.vrcx.connectionFailed")
      : testMessage;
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
    ? t("settings.vrcx.tokenLoadFailed")
    : tokenStatus === null
      ? t("settings.vrcx.tokenChecking")
      : tokenStatus.environment_override
        ? t("settings.vrcx.tokenEnvironment")
        : tokenStatus.configured
          ? t("settings.vrcx.tokenConfigured")
          : t("settings.vrcx.tokenMissing");

  const canCollapse = config.enabled && Boolean(onToggleCollapse);
  const expanded = config.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings vrcx-settings" aria-labelledby="connections-vrcx-title">
      <div
        className={`section-heading connections-feature-heading${canCollapse ? " is-collapsible" : ""}`}
        onClick={canCollapse ? (event) => {
          if (shouldToggleHeadingCollapse(event.target)) onToggleCollapse?.();
        } : undefined}
      >
        <div>
          <RadioTower size={18} />
          <h3 id="connections-vrcx-title">
            <a
              className="vrcx-title-link"
              href="https://github.com/Map1en/VRCX-0"
              target="_blank"
              rel="noopener noreferrer"
              onClick={openRepository}
            >
              {t("settings.vrcx.title")}
              <ExternalLink size={12} aria-hidden="true" />
            </a>
          </h3>
        </div>
        <div className="connections-heading-actions">
          {expanded && (
            <button className="secondary-button" type="button" aria-busy={testing || undefined} disabled={testing || tokenBusy || saveState === "saving"} onClick={() => void testConnection()}>
              <RefreshCw className={testing ? "spin" : undefined} size={14} aria-hidden="true" />
              {testing ? t("settings.vrcx.testing") : t("settings.vrcx.test")}
            </button>
          )}
          {canCollapse && onToggleCollapse && (
            <FeatureCollapseButton
              name={t("settings.vrcx.title")}
              expanded={expanded}
              onToggle={onToggleCollapse}
            />
          )}
          <PreferenceToggle title={t("settings.vrcx.enabled")} hideLabel checked={config.enabled}
            disabled={false} onChange={(enabled) => {
              if (!enabled) {
                setTestFailed(false);
                setTestMessage("");
              }
              onChange({ enabled });
            }} />
        </div>
      </div>

      <SettingsDisclosure open={expanded}>
        <div className={`external-api-runtime-status ${runtimeClass}`} role="status" aria-live="polite">
          <span className="external-api-status-dot" aria-hidden="true" />
          <div className="vrcx-runtime-copy">
            <strong>{t(`settings.vrcx.runtime.${runtimeState}`)}</strong>
            {runtimeDetail && <small>{runtimeDetail}</small>}
            <ErrorDetailDisclosure detail={rawRuntimeError} />
          </div>
        </div>

        <div className="external-api-panel">
          <div className="external-api-address-row">
            <div className="external-api-address-grid vrcx-port-grid">
              <label className="field">
                <span>{t("settings.vrcx.port")}</span>
                <input
                  type="text"
                  inputMode="numeric"
                  value={portText}
                  aria-invalid={Boolean(portError)}
                  aria-describedby={portError ? "vrcx-port-help" : undefined}
                  onChange={(event) => setPortText(event.currentTarget.value.replace(/\D/g, "").slice(0, 5))}
                  onBlur={commitPort}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      event.currentTarget.blur();
                    }
                  }}
                />
                <small id="vrcx-port-help" className={portError ? "error" : undefined}>{portError || t("settings.vrcx.portHint")}</small>
              </label>
            </div>
          </div>
          <PreferenceToggle
            title={t("settings.vrcx.includeInLlmContext")}
            checked={config.include_in_llm_context}
            disabled={false}
            onChange={(include_in_llm_context) => onChange({ include_in_llm_context })}
          />
          <PreferenceToggle
            title={t("settings.vrcx.includeInAsrContext")}
            description={t("settings.vrcx.includeInAsrContextDescription")}
            checked={config.include_in_asr_context}
            disabled={false}
            onChange={(include_in_asr_context) => onChange({ include_in_asr_context })}
          />

          <div className="external-api-token-section">
            <div className="external-api-token-row">
              <span className="external-api-token-copy">
                <span className="external-api-token-title">
                  <KeyRound size={15} aria-hidden="true" />
                  <strong>{t("settings.vrcx.token")}</strong>
                  {tokenState === "configured" && (
                    <small className="external-api-token-status configured">{tokenStatusMessage}</small>
                  )}
                </span>
                {tokenState !== "configured" && (
                  <small className={`external-api-token-status ${tokenState}`}>{tokenStatusMessage}</small>
                )}
              </span>
            </div>
            <div className="external-api-token-input">
              <input
                type="password"
                value={tokenInput}
                autoComplete="off"
                spellCheck={false}
                placeholder={t("settings.vrcx.tokenInput")}
                aria-label={t("settings.vrcx.tokenInput")}
                disabled={tokenBusy || tokenStatus?.environment_override}
                onChange={(event) => setTokenInput(event.currentTarget.value)}
              />
              <div className="external-api-token-actions">
                <button
                  className="api-row-icon-button"
                  type="button"
                  aria-label={t("settings.vrcx.saveToken")}
                  data-tooltip={t("settings.vrcx.saveToken")}
                  disabled={tokenBusy || tokenStatus?.environment_override || !tokenInput.trim()}
                  onClick={() => void saveToken()}
                >
                  <Save size={14} aria-hidden="true" />
                </button>
                {tokenStatus?.stored_configured && (
                  <button
                    className="api-row-icon-button external-api-delete-button"
                    type="button"
                    aria-label={t("settings.vrcx.deleteToken")}
                    data-tooltip={t("settings.vrcx.deleteToken")}
                    disabled={tokenBusy || tokenStatus.environment_override}
                    onClick={(event) => confirmAction.confirm({
                      anchor: event?.currentTarget,
                      title: t("settings.vrcx.deleteToken"),
                      message: t("settings.vrcx.deleteTokenConfirm"),
                      confirmLabel: t("settings.vrcx.deleteToken"),
                      icon: <Trash2 size={15} aria-hidden="true" />,
                      onConfirm: deleteToken,
                    })}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                  </button>
                )}
              </div>
            </div>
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

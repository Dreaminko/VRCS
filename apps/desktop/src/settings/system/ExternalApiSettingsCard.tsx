import { Webhook } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { integrationsApi } from "../../integrations/api";
import type { ExternalApiRuntimeStatus } from "../../integrations/types";
import type { Settings } from "../types";
import type { SaveState } from "../settings-types";
import { PreferenceToggle } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { CollapsibleServerCardHeader } from "./CollapsibleServerCardHeader";
import { ServerTokenSection } from "./ServerTokenSection";
import { deriveRuntimeState, isLoopbackAddress } from "./server-card-utils";
import { useServerToken } from "./useServerToken";

export function ExternalApiSettingsCard({ config, saveState, collapsed = false, onToggleCollapse, onChange }: {
  config: Settings["external_api"];
  saveState: SaveState;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onChange: (patch: Partial<Settings["external_api"]>) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const [runtimeStatus, setRuntimeStatus] = useState<ExternalApiRuntimeStatus | null>(null);
  const [runtimeStatusError, setRuntimeStatusError] = useState(false);
  const [hostError, setHostError] = useState("");
  const [portError, setPortError] = useState("");

  const refreshRuntimeStatus = () => {
    void integrationsApi.externalApiRuntimeStatus().then(
      (status) => {
        setRuntimeStatus(status);
        setRuntimeStatusError(false);
      },
      () => setRuntimeStatusError(true),
    );
  };

  const token = useServerToken({
    loadStatus: integrationsApi.externalApiTokenStatus,
    saveToken: integrationsApi.saveExternalApiToken,
    deleteToken: integrationsApi.deleteExternalApiToken,
    translationPrefix: "settings.system.externalApi",
    confirmAction,
    onTokenSaved: refreshRuntimeStatus,
    onTokenDeleted: refreshRuntimeStatus,
  });

  useEffect(() => {
    setHostError("");
  }, [config.host]);

  useEffect(() => {
    setPortError("");
  }, [config.port]);

  useEffect(() => {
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

  const runtimeState = deriveRuntimeState(config.enabled, runtimeStatus, runtimeStatusError);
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

  const expanded = config.enabled && !collapsed;

  return (
    <section className="connections-settings-group external-api-settings" aria-labelledby="connections-external-api-title">
      <CollapsibleServerCardHeader
        icon={<Webhook size={18} />}
        titleId="connections-external-api-title"
        title={t("settings.system.externalApi.title")}
        toggleTitle={t("settings.system.externalApi.enabled")}
        enabled={config.enabled}
        collapsed={collapsed}
        onToggleCollapse={onToggleCollapse}
        onEnabledChange={(enabled) => onChange({ enabled })}
      />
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
          <ServerTokenSection
            token={token}
            translationPrefix="settings.system.externalApi"
            confirmAction={confirmAction}
          />
        </div>
      </SettingsDisclosure>
      {confirmAction.dialog}
    </section>
  );
}

import { useEffect, useState } from "react";
import { Link, RadioTower, Send } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { AnkiStatus } from "../../anki/types";
import type { Health } from "../../core-client/types";
import type { Settings } from "../types";
import type { ApplySettings, SaveState, SettingOption } from "../settings-types";
import type { ChatboxMessageFormat } from "../../chatbox/types";
import { isValidChatboxCustomFormat } from "../../chatbox/chatbox";
import { playerAudioTrackEnabled } from "../../capture/vrchat-network";
import { PreferenceToggle, Select } from "../SettingsControls";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { ExternalApiSettingsCard } from "../system/ExternalApiSettingsCard";
import { DEFAULT_MCP_SETTINGS, McpSettingsCard } from "../system/McpSettingsCard";
import { VrcxIntegrationSettingsCard } from "../system/VrcxIntegrationSettingsCard";
import { AnkiSettingsSection } from "./AnkiSettingsSection";
import { OscInboundSettingsCard } from "./OscInboundSettingsCard";
import { UniTextSettingsCard } from "./UniTextSettingsCard";

export function ConnectionSettingsSection({
  draft,
  features,
  health,
  saveState,
  applySettings,
  onTest,
  anki,
}: {
  draft: Settings;
  features: Settings["features"];
  health: Health | null;
  saveState: SaveState;
  applySettings: ApplySettings;
  onTest: () => Promise<void>;
  anki: {
    status: AnkiStatus | null;
    busy: boolean;
    message: string;
    portText: string;
    portError: string;
    deckNames: string[];
    modelOptions: SettingOption[];
    frontFieldOptions: SettingOption[];
    backFieldOptions: SettingOption[];
    onLoadStatus: () => Promise<void>;
    onSetPortText: (value: string) => void;
    onCommitPort: () => void;
    onUpdate: <K extends keyof Settings["anki"]>(key: K, value: Settings["anki"][K]) => void;
  };
}) {
  const { t } = useTranslation();
  const [portText, setPortText] = useState(String(draft.osc.port));
  const [portError, setPortError] = useState("");
  const oscMessageFormat = draft.osc.message_format ?? "original_newline_translation";
  const oscOverflowPolicy = draft.osc.overflow_policy ?? "split";
  const oscChunkInterval = draft.osc.chunk_interval_seconds ?? 8;
  const [customFormatText, setCustomFormatText] = useState(draft.osc.custom_format ?? "");
  const [customFormatError, setCustomFormatError] = useState("");
  const [chunkIntervalText, setChunkIntervalText] = useState(String(oscChunkInterval));
  const [chunkIntervalError, setChunkIntervalError] = useState("");
  const [testing, setTesting] = useState(false);
  const [message, setMessage] = useState("");
  const [testFailed, setTestFailed] = useState(false);

  useEffect(() => {
    setPortText(String(draft.osc.port));
    setPortError("");
  }, [draft.osc.port, draft.osc.inbound?.enabled, draft.osc.inbound?.port]);
  useEffect(() => {
    setCustomFormatText(draft.osc.custom_format ?? "");
    setCustomFormatError("");
  }, [draft.osc.custom_format, oscMessageFormat]);
  useEffect(() => {
    setChunkIntervalText(String(oscChunkInterval));
    setChunkIntervalError("");
  }, [oscChunkInterval]);
  useEffect(() => {
    if (!draft.osc.enabled) {
      setTestFailed(false);
      setMessage("");
    }
  }, [draft.osc.enabled]);

  const commitPort = () => {
    const port = Number(portText);
    if (!Number.isInteger(port) || port < 1 || port > 65_535) {
      setPortError(t("settings.osc.invalidPort"));
      return;
    }
    if (draft.osc.inbound?.enabled && port === draft.osc.inbound.port) {
      setPortError(t("settings.oscInbound.portConflictOsc"));
      return;
    }
    setPortError("");
    applySettings((current) => ({
      ...current,
      osc: { ...current.osc, port },
    }));
  };

  const commitCustomFormat = () => {
    if (!isValidChatboxCustomFormat(customFormatText)) {
      setCustomFormatError(t("chatbox.invalidCustomFormat"));
      return;
    }
    setCustomFormatError("");
    if (customFormatText === (draft.osc.custom_format ?? "")) return;
    applySettings((current) => ({
      ...current,
      osc: { ...current.osc, message_format: "custom", custom_format: customFormatText },
    }));
  };

  const commitChunkInterval = () => {
    const chunk_interval_seconds = Number(chunkIntervalText);
    if (!Number.isInteger(chunk_interval_seconds) || chunk_interval_seconds < 0 || chunk_interval_seconds > 60) {
      setChunkIntervalError(t("settings.osc.invalidChunkInterval"));
      return;
    }
    setChunkIntervalError("");
    if (chunk_interval_seconds === oscChunkInterval) return;
    applySettings((current) => ({
      ...current,
      osc: { ...current.osc, chunk_interval_seconds },
    }));
  };

  const test = async () => {
    setTesting(true);
    setMessage("");
    setTestFailed(false);
    try {
      await onTest();
      setMessage(t("settings.osc.testQueued"));
    } catch {
      setTestFailed(true);
      setMessage(t("settings.osc.testFailed"));
    } finally {
      setTesting(false);
    }
  };

  const runtime = health?.osc;
  const state = !draft.osc.enabled
    ? "disabled"
    : testFailed || runtime?.status === "error"
      ? "error"
      : "ready";
  const statusKey = state === "error"
    ? "error"
    : runtime?.send_gate === "blocked_vrchat_muted"
      ? "muted"
      : runtime?.send_gate === "blocked_mute_unknown"
        ? "unknown"
        : state;
  const statusDetail = runtime?.last_error
    || (runtime?.send_gate === "blocked_mute_unknown" ? health?.vrchat_mute_sync?.last_error : null)
    || message
    || t("settings.osc.statusHint");
  const updateExternalApi = (patch: Partial<Settings["external_api"]>) => {
    applySettings((current) => ({
      ...current,
      external_api: { ...current.external_api, ...patch },
    }));
  };
  const updateMcp = (patch: Partial<NonNullable<Settings["mcp"]>>) => {
    applySettings((current) => ({
      ...current,
      mcp: {
        ...DEFAULT_MCP_SETTINGS,
        ...current.mcp,
        ...patch,
        permissions: {
          ...DEFAULT_MCP_SETTINGS.permissions,
          ...current.mcp?.permissions,
          ...patch.permissions,
        },
      },
    }));
  };
  const updateVrcx = (patch: Partial<Settings["vrcx"]>) => {
    applySettings((current) => ({
      ...current,
      vrcx: { ...current.vrcx, ...patch },
    }));
  };
  const updateUniText = (patch: Partial<Settings["unitext"]>) => {
    applySettings((current) => ({
      ...current,
      unitext: { ...current.unitext, ...patch },
    }));
  };
  const updateOscInbound = (patch: Partial<NonNullable<Settings["osc"]["inbound"]>>) => {
    applySettings((current) => ({
      ...current,
      osc: {
        ...current.osc,
        inbound: {
          enabled: false,
          port: 9002,
          intercept_chatbox_input: true,
          forward_unmatched: true,
          ...current.osc.inbound,
          ...patch,
        },
      },
    }));
  };

  return (
    <div className="settings-section settings-section-active connections-section" id="settings-panel-connections" role="tabpanel" aria-labelledby="settings-tab-connections">
      <div className="section-heading connections-page-heading">
        <div>
          <Link size={18} />
          <h2>{t("settings.connections.title")}</h2>
        </div>
      </div>
      <div className="connections-settings-list">
        <section className="connections-settings-group osc-section" aria-labelledby="connections-osc-title">
          <div className="section-heading connections-feature-heading">
            <div>
              <RadioTower size={18} />
              <h3 id="connections-osc-title">{t("settings.osc.title")}</h3>
            </div>
            <div className="connections-heading-actions">
              {draft.osc.enabled && (
                <button className="secondary-button" type="button" disabled={testing || saveState === "saving"} onClick={() => void test()}>
                  <Send size={15} />
                  {testing ? t("settings.osc.testing") : t("settings.osc.test")}
                </button>
              )}
              <PreferenceToggle title={t("settings.osc.enable")} hideLabel checked={draft.osc.enabled}
                disabled={false} onChange={(enabled) => applySettings((current) => ({
                  ...current,
                  osc: { ...current.osc, enabled },
                }))} />
            </div>
          </div>

          <SettingsDisclosure open={draft.osc.enabled}>
            <div className={`osc-connection ${state}`} aria-live="polite">
              <span className="osc-connection-dot" aria-hidden="true" />
              <div>
                <strong>{t(`settings.osc.status.${statusKey}`)}</strong>
                <p>{statusDetail}</p>
              </div>
              <code>{runtime?.target || `127.0.0.1:${draft.osc.port}`}</code>
            </div>
          </SettingsDisclosure>

          <SettingsDisclosure open={draft.osc.enabled}>
            <div className="osc-panel enabled">
              <div className="settings-toggle-list settings-feature-toggle">
                <div className="osc-strategy-setting">
                  <strong>{t("settings.osc.translationStrategy")}</strong>
                  <Select
                    label={t("settings.osc.translationStrategy")}
                    hideLabel
                    value={draft.osc.translation_strategy}
                    disabled={false}
                    options={[
                      { value: "preferred_only", label: t("settings.osc.translationStrategies.preferredOnly") },
                      { value: "round_robin", label: t("settings.osc.translationStrategies.roundRobin") },
                      { value: "all_languages", label: t("settings.osc.translationStrategies.allLanguages") },
                    ]}
                    onChange={(translation_strategy) => applySettings((current) => ({
                      ...current,
                      osc: {
                        ...current.osc,
                        translation_strategy: translation_strategy as Settings["osc"]["translation_strategy"],
                      },
                    }))}
                  />
                </div>
                <div className="osc-strategy-setting">
                  <strong>{t("settings.osc.messageFormat")}</strong>
                  <Select
                    label={t("settings.osc.messageFormat")}
                    hideLabel
                    value={oscMessageFormat}
                    disabled={false}
                    options={[
                      { value: "original_newline_translation", label: t("chatbox.formats.originalFirst") },
                      { value: "translation_newline_original", label: t("chatbox.formats.translationFirst") },
                      { value: "slash_separated", label: t("chatbox.formats.slash") },
                      { value: "custom", label: t("chatbox.formats.custom") },
                    ]}
                    onChange={(next) => {
                      const message_format = next as ChatboxMessageFormat;
                      if (message_format === "custom" && !isValidChatboxCustomFormat(customFormatText)) {
                        const nextCustom = "{original} / {translation}";
                        setCustomFormatText(nextCustom);
                        setCustomFormatError("");
                        applySettings((current) => ({
                          ...current,
                          osc: { ...current.osc, message_format, custom_format: nextCustom },
                        }));
                        return;
                      }
                      setCustomFormatError("");
                      applySettings((current) => ({
                        ...current,
                        osc: { ...current.osc, message_format },
                      }));
                    }}
                  />
                </div>
                {oscMessageFormat === "custom" && (
                  <label className="osc-custom-format-setting">
                    <span>{t("settings.osc.customFormat")}</span>
                    <input
                      type="text"
                      maxLength={200}
                      placeholder="{original} / {translation}"
                      value={customFormatText}
                      aria-invalid={Boolean(customFormatError)}
                      aria-describedby={customFormatError ? "osc-custom-format-help" : undefined}
                      onChange={(event) => {
                        const next = event.target.value;
                        setCustomFormatText(next);
                        setCustomFormatError(isValidChatboxCustomFormat(next) ? "" : t("chatbox.invalidCustomFormat"));
                      }}
                      onBlur={commitCustomFormat}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          event.currentTarget.blur();
                        }
                      }}
                    />
                    {customFormatError && <small id="osc-custom-format-help" className="error">{customFormatError}</small>}
                  </label>
                )}
                <div className="osc-strategy-setting">
                  <strong>{t("settings.osc.overflowPolicy")}</strong>
                  <Select
                    label={t("settings.osc.overflowPolicy")}
                    hideLabel
                    value={oscOverflowPolicy}
                    disabled={false}
                    options={[
                      { value: "split", label: t("settings.osc.overflowPolicies.split") },
                      { value: "smart_truncate", label: t("settings.osc.overflowPolicies.smartTruncate") },
                    ]}
                    onChange={(overflow_policy) => applySettings((current) => ({
                      ...current,
                      osc: {
                        ...current.osc,
                        overflow_policy: overflow_policy as "smart_truncate" | "split",
                      },
                    }))}
                  />
                </div>
                <PreferenceToggle
                  title={t("settings.osc.preserveOriginal")}
                  description={t("settings.osc.preserveOriginalDescription")}
                  checked={draft.osc.preserve_original_text}
                  disabled={false}
                  onChange={(preserve_original_text) => applySettings((current) => ({
                    ...current,
                    osc: { ...current.osc, preserve_original_text },
                  }))}
                />
                <PreferenceToggle
                  title={t("settings.osc.muteSync")}
                  checked={draft.osc.mute_sync_enabled}
                  disabled={false}
                  onChange={(mute_sync_enabled) => applySettings((current) => ({
                    ...current,
                    osc: { ...current.osc, mute_sync_enabled },
                  }))}
                />
              </div>

              <div className="osc-endpoint-row">
                <div className="osc-endpoint-field">
                  <span>{t("settings.osc.address")}</span>
                  <code className="osc-address-value">127.0.0.1</code>
                </div>
                <label className="osc-endpoint-field osc-port-field">
                  <span>{t("settings.osc.port")}</span>
                  <input
                    type="text"
                    inputMode="numeric"
                    value={portText}
                    aria-invalid={Boolean(portError)}
                    aria-describedby={portError ? "osc-port-help" : undefined}
                    onChange={(event) => setPortText(event.target.value.replace(/\D/g, "").slice(0, 5))}
                    onBlur={commitPort}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        event.currentTarget.blur();
                      }
                    }}
                  />
                  {portError && <small id="osc-port-help" className="error">{portError}</small>}
                </label>
                <label className="osc-endpoint-field osc-port-field">
                  <span>{t("settings.osc.chunkIntervalSeconds")}</span>
                  <input
                    type="text"
                    inputMode="numeric"
                    value={chunkIntervalText}
                    aria-invalid={Boolean(chunkIntervalError)}
                    aria-describedby={chunkIntervalError ? "osc-chunk-interval-help" : undefined}
                    onChange={(event) => setChunkIntervalText(event.target.value.replace(/\D/g, "").slice(0, 2))}
                    onBlur={commitChunkInterval}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        event.currentTarget.blur();
                      }
                    }}
                  />
                  {chunkIntervalError && <small id="osc-chunk-interval-help" className="error">{chunkIntervalError}</small>}
                </label>
              </div>
              <InlineAlert tone="warning" compact className="osc-chunk-warning">
                {t("settings.osc.chunkIntervalWarning")}
              </InlineAlert>
            </div>
          </SettingsDisclosure>
        </section>
        <OscInboundSettingsCard
          config={draft.osc.inbound}
          runtime={health?.osc_inbound}
          oscEnabled={draft.osc.enabled}
          oscPort={draft.osc.port}
          unitextEnabled={draft.unitext.enabled}
          unitextPort={draft.unitext.port}
          onChange={updateOscInbound}
        />
        <UniTextSettingsCard
          config={draft.unitext}
          runtime={health?.unitext}
          saveState={saveState}
          oscInboundEnabled={Boolean(draft.osc.inbound?.enabled)}
          oscInboundPort={draft.osc.inbound?.port ?? 9002}
          playerAudioEnabled={playerAudioTrackEnabled(draft)}
          onChange={updateUniText}
        />
        {features.anki && <AnkiSettingsSection
          draft={draft}
          status={anki.status}
          busy={anki.busy}
          message={anki.message}
          portText={anki.portText}
          portError={anki.portError}
          deckNames={anki.deckNames}
          modelOptions={anki.modelOptions}
          frontFieldOptions={anki.frontFieldOptions}
          backFieldOptions={anki.backFieldOptions}
          onLoadStatus={anki.onLoadStatus}
          onSetPortText={anki.onSetPortText}
          onCommitPort={anki.onCommitPort}
          onUpdate={anki.onUpdate}
        />}
        {features.vrcx && <VrcxIntegrationSettingsCard
          config={draft.vrcx}
          saveState={saveState}
          onChange={updateVrcx}
        />}
        {features.external_api && <ExternalApiSettingsCard
          config={draft.external_api}
          saveState={saveState}
          onChange={updateExternalApi}
        />}
        {features.mcp && <McpSettingsCard
          config={draft.mcp}
          serverPort={draft.server?.port ?? 8766}
          externalApiEnabled={Boolean(features.external_api && draft.external_api.enabled)}
          externalApiPort={draft.external_api.port}
          saveState={saveState}
          onChange={updateMcp}
        />}
      </div>
    </div>
  );
}

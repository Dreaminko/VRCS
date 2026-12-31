import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ChevronsDownUp, ChevronsUpDown, Link, RadioTower, Send } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { AnkiStatus } from "../../anki/types";
import { useHealthSelector } from "../../core-client/health-store";
import { shallowEqual } from "../../shared/external-store";
import type { Settings } from "../types";
import type { ApplySettings, SaveState, SettingOption } from "../settings-types";
import type { ChatboxMessageFormat } from "../../chatbox/types";
import { isValidChatboxCustomFormat } from "../../chatbox/chatbox";
import { localizedError } from "../../shared/app-utils";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { playerAudioTrackEnabled } from "../../capture/vrchat-network";
import { NumericStepperInput, PreferenceToggle, Select } from "../SettingsControls";
import { FeatureCollapseButton } from "../components/FeatureCollapseButton";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import {
  readCollapsedConnectionCards,
  saveCollapsedConnectionCards,
  shouldToggleHeadingCollapse,
  type ConnectionFeatureId,
} from "../connections-collapse";
import type { OrderableFeatureItem } from "../feature-order";
import { isUnitextEffectivelyEnabled } from "../feature-availability";
import { useDynamicFeatureOrder } from "../hooks/useDynamicFeatureOrder";
import { ExternalApiSettingsCard } from "../system/ExternalApiSettingsCard";
import { DEFAULT_LAN_DISPLAY_SETTINGS, LanDisplaySettingsCard } from "../system/LanDisplaySettingsCard";
import { DEFAULT_LAN_SERVER_SETTINGS, LanServerSettingsCard } from "../system/LanServerSettingsCard";
import { DEFAULT_MCP_SETTINGS, McpSettingsCard } from "../system/McpSettingsCard";
import { VrcxIntegrationSettingsCard } from "../system/VrcxIntegrationSettingsCard";
import { AnkiSettingsSection } from "./AnkiSettingsSection";
import { OscInboundSettingsCard } from "./OscInboundSettingsCard";
import { UniTextSettingsCard } from "./UniTextSettingsCard";

export function ConnectionSettingsSection({
  draft,
  features,
  saveState,
  applySettings,
  onTest,
  highlightRequest = null,
  anki,
}: {
  draft: Settings;
  features: Settings["features"];
  saveState: SaveState;
  applySettings: ApplySettings;
  onTest: () => Promise<void>;
  highlightRequest?: { text: string; token: number } | null;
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
  const [testing, setTesting] = useState(false);
  const [message, setMessage] = useState("");
  const [testFailed, setTestFailed] = useState(false);

  useEffect(() => {
    setPortText(String(draft.osc.port));
    setPortError("");
  }, [draft.osc.port, features.osc_inbound, draft.osc.inbound?.enabled, draft.osc.inbound?.port]);
  useEffect(() => {
    setCustomFormatText(draft.osc.custom_format ?? "");
    setCustomFormatError("");
  }, [draft.osc.custom_format, oscMessageFormat]);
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
    if (features.osc_inbound && draft.osc.inbound?.enabled && port === draft.osc.inbound.port) {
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

  const test = async () => {
    if (testing) return;
    setTesting(true);
    setMessage("");
    setTestFailed(false);
    try {
      await onTest();
      setMessage(t("settings.osc.testQueued"));
    } catch (reason) {
      setTestFailed(true);
      setMessage(localizedError(reason, t, "settings.osc.testFailed"));
    } finally {
      setTesting(false);
    }
  };

  const connectionHealth = useHealthSelector(
    (health) => ({
      osc: health?.osc,
      unitext: health?.unitext,
      vrchatMuteLastError: health?.vrchat_mute_sync?.last_error ?? null,
    }),
    (previous, next) =>
      previous.vrchatMuteLastError === next.vrchatMuteLastError
      && shallowEqual(previous.osc, next.osc)
      && shallowEqual(previous.unitext, next.unitext),
  );
  const runtime = connectionHealth.osc;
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
    || (runtime?.send_gate === "blocked_mute_unknown" ? connectionHealth.vrchatMuteLastError : null)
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
  const updateLanServer = (patch: Partial<NonNullable<Settings["lan_server"]>>) => {
    applySettings((current) => ({
      ...current,
      lan_server: {
        ...DEFAULT_LAN_SERVER_SETTINGS,
        ...current.lan_server,
        ...patch,
        exports: {
          ...DEFAULT_LAN_SERVER_SETTINGS.exports,
          ...current.lan_server?.exports,
          ...patch.exports,
        },
      },
    }));
  };
  const updateLanDisplay = (patch: Partial<NonNullable<Settings["lan_display"]>>) => {
    applySettings((current) => ({
      ...current,
      lan_display: {
        ...DEFAULT_LAN_DISPLAY_SETTINGS,
        ...current.lan_display,
        ...patch,
        permissions: {
          ...DEFAULT_LAN_DISPLAY_SETTINGS.permissions,
          ...current.lan_display?.permissions,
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

  const oscInboundEnabled = Boolean(features.osc_inbound && draft.osc.inbound?.enabled);
  const unitextEnabled = isUnitextEffectivelyEnabled({ features, unitext: draft.unitext });
  const ankiEnabled = Boolean(draft.anki?.enabled);
  const vrcxEnabled = Boolean(draft.vrcx?.enabled);
  const externalApiEnabled = Boolean(draft.external_api?.enabled);
  const mcpEnabled = Boolean(draft.mcp?.enabled);
  const lanServerEnabled = Boolean(draft.lan_server?.enabled);
  const lanDisplayEnabled = Boolean(draft.lan_display?.enabled);

  const connectionFeatureItems = useMemo<Array<OrderableFeatureItem<ConnectionFeatureId>>>(() => {
    const items: Array<OrderableFeatureItem<ConnectionFeatureId>> = [
      { id: "osc", enabled: draft.osc.enabled },
    ];
    if (features.osc_inbound) items.push({ id: "osc_inbound", enabled: oscInboundEnabled });
    if (features.unitext) items.push({ id: "unitext", enabled: unitextEnabled });
    if (features.anki) items.push({ id: "anki", enabled: ankiEnabled });
    if (features.vrcx) items.push({ id: "vrcx", enabled: vrcxEnabled });
    if (features.external_api) items.push({ id: "external_api", enabled: externalApiEnabled });
    if (features.mcp) items.push({ id: "mcp", enabled: mcpEnabled });
    if (features.lan_server) items.push({ id: "lan_server", enabled: lanServerEnabled });
    if (features.lan_display) items.push({ id: "lan_display", enabled: lanDisplayEnabled });
    return items;
  }, [
    draft.osc.enabled,
    features.osc_inbound,
    oscInboundEnabled,
    features.unitext,
    unitextEnabled,
    features.anki,
    ankiEnabled,
    features.vrcx,
    vrcxEnabled,
    features.external_api,
    externalApiEnabled,
    features.mcp,
    mcpEnabled,
    features.lan_server,
    lanServerEnabled,
    features.lan_display,
    lanDisplayEnabled,
  ]);

  const [collapsedCards, setCollapsedCards] = useState<Set<ConnectionFeatureId>>(readCollapsedConnectionCards);
  const previousEnabledRef = useRef<Map<ConnectionFeatureId, boolean>>(
    new Map(connectionFeatureItems.map((item) => [item.id, item.enabled])),
  );

  const updateCollapsedCards = (
    updater: (current: Set<ConnectionFeatureId>) => Set<ConnectionFeatureId>,
    persist = true,
  ) => {
    setCollapsedCards((current) => {
      const next = updater(current);
      if (next === current) return current;
      if (persist) saveCollapsedConnectionCards(next);
      return next;
    });
  };

  useEffect(() => {
    const previous = previousEnabledRef.current;
    const changedIds: ConnectionFeatureId[] = [];
    for (const item of connectionFeatureItems) {
      const prev = previous.get(item.id);
      if (prev !== undefined && prev !== item.enabled) {
        changedIds.push(item.id);
      }
    }
    previousEnabledRef.current = new Map(connectionFeatureItems.map((item) => [item.id, item.enabled]));
    if (!changedIds.length) return;
    updateCollapsedCards((current) => {
      if (!changedIds.some((id) => current.has(id))) return current;
      const next = new Set(current);
      for (const id of changedIds) next.delete(id);
      return next;
    });
  }, [connectionFeatureItems]);

  useEffect(() => {
    const targetText = highlightRequest?.text.trim().toLocaleLowerCase();
    if (!targetText) return;
    const panel = typeof document !== "undefined" ? document.getElementById("settings-panel-connections") : null;
    if (panel) {
      const headings = Array.from(panel.querySelectorAll("h3"));
      if (headings.some((heading) => heading.textContent?.trim().toLocaleLowerCase().includes(targetText))) {
        return;
      }
    }
    updateCollapsedCards((current) => {
      if (current.size === 0) return current;
      return new Set();
    }, false);
  }, [highlightRequest?.text, highlightRequest?.token]);

  const toggleCardCollapsed = (id: ConnectionFeatureId) => {
    updateCollapsedCards((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const enabledFeatureIds = useMemo(
    () => connectionFeatureItems.filter((item) => item.enabled).map((item) => item.id),
    [connectionFeatureItems],
  );
  const allEnabledCollapsed = enabledFeatureIds.length > 0
    && enabledFeatureIds.every((id) => collapsedCards.has(id));
  const toggleAllCollapsed = () => {
    updateCollapsedCards((current) => {
      const next = new Set(current);
      if (allEnabledCollapsed) {
        for (const id of enabledFeatureIds) next.delete(id);
      } else {
        for (const id of enabledFeatureIds) next.add(id);
      }
      return next;
    });
  };

  const featureOrder = useDynamicFeatureOrder(connectionFeatureItems);

  const renderConnectionCard = (id: ConnectionFeatureId): ReactNode => {
    const isCollapsed = collapsedCards.has(id);
    switch (id) {
      case "osc": {
        const oscCanCollapse = draft.osc.enabled;
        const oscExpanded = draft.osc.enabled && !isCollapsed;
        return (
          <section className="connections-settings-group osc-section" aria-labelledby="connections-osc-title">
            <div
              className={`section-heading connections-feature-heading${oscCanCollapse ? " is-collapsible" : ""}`}
              onClick={oscCanCollapse ? (event) => {
                if (shouldToggleHeadingCollapse(event.target)) toggleCardCollapsed("osc");
              } : undefined}
            >
              <div>
                <RadioTower size={18} />
                <h3 id="connections-osc-title">{t("settings.osc.title")}</h3>
              </div>
              <div className="connections-heading-actions">
                {oscExpanded && (
                  <button className="secondary-button" type="button" aria-busy={testing || undefined} disabled={testing || saveState === "saving"} onClick={() => void test()}>
                    <Send size={15} />
                    {testing ? t("settings.osc.testing") : t("settings.osc.test")}
                  </button>
                )}
                {oscCanCollapse && (
                  <FeatureCollapseButton
                    name={t("settings.osc.title")}
                    expanded={oscExpanded}
                    onToggle={() => toggleCardCollapsed("osc")}
                  />
                )}
                <PreferenceToggle title={t("settings.osc.enable")} hideLabel checked={draft.osc.enabled}
                  disabled={false} onChange={(enabled) => applySettings((current) => ({
                    ...current,
                    osc: { ...current.osc, enabled },
                  }))} />
              </div>
            </div>

            <SettingsDisclosure open={oscExpanded}>
              <div className={`osc-connection ${state}`} aria-live="polite">
                <span className="osc-connection-dot" aria-hidden="true" />
                <div>
                  <strong>{t(`settings.osc.status.${statusKey}`)}</strong>
                  <p>{statusDetail}</p>
                </div>
                <code>{runtime?.target || `127.0.0.1:${draft.osc.port}`}</code>
              </div>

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
                          if (isImeComposingEvent(event)) return;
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
                  {oscOverflowPolicy === "split" && (
                    <div className="osc-strategy-setting">
                      <strong>{t("settings.osc.chunkIntervalSeconds")}</strong>
                      <NumericStepperInput
                        label={t("settings.osc.chunkIntervalSeconds")}
                        value={oscChunkInterval}
                        min={2}
                        max={60}
                        unit="s"
                        onChange={(chunk_interval_seconds) => applySettings((current) => ({
                          ...current,
                          osc: { ...current.osc, chunk_interval_seconds },
                        }))}
                      />
                    </div>
                  )}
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
                </div>
              </div>
            </SettingsDisclosure>
          </section>
        );
      }
      case "osc_inbound":
        return (
          <OscInboundSettingsCard
            config={draft.osc.inbound}
            oscEnabled={draft.osc.enabled}
            oscPort={draft.osc.port}
            unitextEnabled={unitextEnabled}
            unitextPort={draft.unitext.port}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("osc_inbound")}
            onChange={updateOscInbound}
          />
        );
      case "unitext":
        return (
          <UniTextSettingsCard
            config={draft.unitext}
            runtime={connectionHealth.unitext}
            saveState={saveState}
            oscInboundEnabled={oscInboundEnabled}
            oscInboundPort={draft.osc.inbound?.port ?? 9002}
            playerAudioEnabled={playerAudioTrackEnabled(draft)}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("unitext")}
            onChange={updateUniText}
          />
        );
      case "anki":
        return (
          <AnkiSettingsSection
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
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("anki")}
          />
        );
      case "vrcx":
        return (
          <VrcxIntegrationSettingsCard
            config={draft.vrcx}
            saveState={saveState}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("vrcx")}
            onChange={updateVrcx}
          />
        );
      case "external_api":
        return (
          <ExternalApiSettingsCard
            config={draft.external_api}
            saveState={saveState}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("external_api")}
            onChange={updateExternalApi}
          />
        );
      case "mcp":
        return (
          <McpSettingsCard
            config={draft.mcp}
            serverPort={draft.server?.port ?? 8766}
            externalApiEnabled={Boolean(features.external_api && draft.external_api.enabled)}
            externalApiPort={draft.external_api.port}
            saveState={saveState}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("mcp")}
            onChange={updateMcp}
          />
        );
      case "lan_server":
        return (
          <LanServerSettingsCard
            config={draft.lan_server}
            serverPort={draft.server?.port ?? 8766}
            externalApiEnabled={Boolean(features.external_api && draft.external_api.enabled)}
            externalApiPort={draft.external_api.port}
            mcpEnabled={Boolean(features.mcp && mcpEnabled)}
            mcpPort={draft.mcp?.port ?? 8768}
            lanDisplayEnabled={Boolean(features.lan_display && lanDisplayEnabled)}
            lanDisplayPort={draft.lan_display?.port ?? 8770}
            saveState={saveState}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("lan_server")}
            onChange={updateLanServer}
          />
        );
      case "lan_display":
        return (
          <LanDisplaySettingsCard
            config={draft.lan_display}
            serverPort={draft.server?.port ?? 8766}
            externalApiEnabled={Boolean(features.external_api && draft.external_api.enabled)}
            externalApiPort={draft.external_api.port}
            mcpEnabled={Boolean(features.mcp && mcpEnabled)}
            mcpPort={draft.mcp?.port ?? 8768}
            lanServerEnabled={Boolean(features.lan_server && lanServerEnabled)}
            lanServerPort={draft.lan_server?.port ?? 8769}
            saveState={saveState}
            collapsed={isCollapsed}
            onToggleCollapse={() => toggleCardCollapsed("lan_display")}
            onChange={updateLanDisplay}
          />
        );
    }
  };

  return (
    <div className="settings-section settings-section-active connections-section" id="settings-panel-connections" role="tabpanel" aria-labelledby="settings-tab-connections">
      <div className="section-heading connections-page-heading">
        <div>
          <Link size={18} />
          <h2>{t("settings.connections.title")}</h2>
        </div>
        {enabledFeatureIds.length >= 2 && (
          <button
            className="secondary-button connections-bulk-collapse-button"
            type="button"
            onClick={toggleAllCollapsed}
          >
            {allEnabledCollapsed ? <ChevronsUpDown size={15} aria-hidden="true" /> : <ChevronsDownUp size={15} aria-hidden="true" />}
            {t(allEnabledCollapsed ? "settings.connections.expandAll" : "settings.connections.collapseAll")}
          </button>
        )}
      </div>
      <div
        className="connections-settings-list"
        ref={featureOrder.bindContainerRef}
        {...featureOrder.containerProps}
      >
        {featureOrder.orderedIds.map((id) => (
          <div
            key={id}
            ref={featureOrder.bindItemRef(id)}
            className="connections-feature-item"
            data-feature-order-id={id}
          >
            {renderConnectionCard(id)}
          </div>
        ))}
      </div>
    </div>
  );
}

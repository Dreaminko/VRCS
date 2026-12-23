import { useTranslation } from "react-i18next";
import { PlusCircle, RefreshCw } from "lucide-react";

import type { AnkiStatus } from "../../anki/types";
import type { Settings } from "../types";
import type { SettingOption } from "../settings-types";
import { DeckTreeSelect, PreferenceToggle, Select } from "../SettingsControls";
import { FeatureCollapseButton } from "../components/FeatureCollapseButton";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { shouldToggleHeadingCollapse } from "../connections-collapse";

export function AnkiSettingsSection({
  draft,
  status,
  busy,
  message,
  portText,
  portError,
  deckNames,
  modelOptions,
  frontFieldOptions,
  backFieldOptions,
  onLoadStatus,
  onSetPortText,
  onCommitPort,
  onUpdate,
  collapsed = false,
  onToggleCollapse,
}: {
  draft: Settings;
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
  collapsed?: boolean;
  onToggleCollapse?: () => void;
}) {
  const { t } = useTranslation();
  const ankiStatus = status;
  const ankiBusy = busy;
  const ankiMessage = message;
  const ankiPortText = portText;
  const ankiPortError = portError;
  const ankiDeckNames = deckNames;
  const ankiModelOptions = modelOptions;
  const ankiFieldOptions = frontFieldOptions;
  const ankiBackFieldOptions = backFieldOptions;
  const loadAnkiStatus = onLoadStatus;
  const setAnkiPortText = onSetPortText;
  const commitAnkiPort = onCommitPort;
  const updateAnki = onUpdate;
  const canCollapse = draft.anki.enabled && Boolean(onToggleCollapse);
  const expanded = draft.anki.enabled && !collapsed;
  return (
    <section className="connections-settings-group anki-section" aria-labelledby="connections-anki-title">
      <div
        className={`section-heading connections-feature-heading${canCollapse ? " is-collapsible" : ""}`}
        onClick={canCollapse ? (event) => {
          if (shouldToggleHeadingCollapse(event.target)) onToggleCollapse?.();
        } : undefined}
      >
        <div>
          <PlusCircle size={18} />
          <h3 id="connections-anki-title">{t("settings.anki.title")}</h3>
        </div>
        <div className="connections-heading-actions">
          {expanded && (
            <button className="secondary-button" type="button" disabled={ankiBusy} onClick={() => void loadAnkiStatus()}>
              <RefreshCw className={ankiBusy ? "spin" : ""} size={15} />
              {ankiBusy ? t("common.checking") : t("common.checkAgain")}
            </button>
          )}
          {canCollapse && onToggleCollapse && (
            <FeatureCollapseButton
              name={t("settings.anki.title")}
              expanded={expanded}
              onToggle={onToggleCollapse}
            />
          )}
          <PreferenceToggle title={t("settings.anki.enable")} hideLabel checked={draft.anki.enabled}
            disabled={false} onChange={(enabled) => updateAnki("enabled", enabled)} />
        </div>
      </div>

      <SettingsDisclosure open={expanded}>
        <div className={`anki-connection ${ankiBusy ? "checking" : ankiStatus?.connected ? (ankiStatus.configuration_valid ? "ready" : "needs-setup") : "offline"}`} role="status" aria-live="polite">
          <span className="anki-connection-dot" aria-hidden="true" />
          <div>
            <strong>
              {ankiBusy
                ? t("settings.anki.checking")
                : ankiStatus?.connected
                  ? ankiStatus.configuration_valid
                    ? t("settings.anki.ready")
                    : t("settings.anki.needsSetup")
                  : t("settings.anki.offline")}
            </strong>
            <p>{ankiMessage || t("settings.anki.startHint")}</p>
          </div>
          <code>
            {ankiStatus?.version ? `API v${ankiStatus.version}` : `127.0.0.1:${draft.anki.port}`}
          </code>
        </div>

        <div className="anki-panel enabled">
          <div className="anki-endpoint-row">
            <div className="anki-endpoint-field">
              <span>{t("settings.anki.address")}</span>
              <code className="anki-address-value">127.0.0.1</code>
            </div>
            <label className="anki-port-field">
              <span>{t("settings.anki.port")}</span>
              <input
                type="text"
                inputMode="numeric"
                value={ankiPortText}
                aria-invalid={Boolean(ankiPortError)}
                aria-describedby={ankiPortError ? "anki-port-help" : undefined}
                onChange={(event) => setAnkiPortText(event.target.value.replace(/\D/g, "").slice(0, 5))}
                onBlur={commitAnkiPort}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    event.currentTarget.blur();
                  }
                }}
              />
              {ankiPortError && <small id="anki-port-help" className="error">{ankiPortError}</small>}
            </label>
          </div>

          <div className="form-grid anki-mapping-grid">
            <DeckTreeSelect
              label={t("settings.anki.deck")}
              helper={ankiStatus?.connected ? undefined : t("settings.anki.deckOffline")}
              value={draft.anki.deck}
              decks={ankiDeckNames}
              disabled={!ankiStatus?.connected || ankiBusy}
              onChange={(value) => updateAnki("deck", value)}
            />
            <Select
              label={t("settings.anki.noteType")}
              helper={ankiStatus?.connected ? undefined : t("settings.anki.noteTypeOffline")}
              value={draft.anki.model}
              options={ankiModelOptions}
              disabled={!ankiStatus?.connected || ankiBusy}
              onChange={(value) => updateAnki("model", value)}
            />
            <Select
              label={t("settings.anki.frontField")}
              value={draft.anki.front_field}
              options={ankiFieldOptions}
              disabled={!ankiStatus?.connected || !ankiStatus.fields.length || ankiBusy}
              onChange={(value) => updateAnki("front_field", value)}
            />
            <Select
              label={t("settings.anki.backField")}
              value={draft.anki.back_field}
              options={ankiBackFieldOptions}
              disabled={!ankiStatus?.connected || !ankiStatus.fields.length || ankiBusy}
              onChange={(value) => updateAnki("back_field", value)}
            />
          </div>
        </div>
      </SettingsDisclosure>
    </section>
  );
}

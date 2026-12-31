import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { MemoryStick, RefreshCw } from "lucide-react";
import { ModalDialog } from "../shared/ui/ModalDialog";
import { InlineAlert } from "../shared/ui/InlineAlert";
import type { PlayerAudioStart } from "./usePlayerAudioStart";

type Memory = PlayerAudioStart["memory"];

function statusKey(memory: Memory) {
  if (memory.status?.supported === false) return "desktopOnly";
  if (memory.status?.enabled === true) return "enabled";
  if (memory.status?.enabled === false) return "disabled";
  if (memory.busy) return "checking";
  return "unknown";
}

export function MemoryCompressionControls({ memory }: { memory: Memory }) {
  const { t } = useTranslation();
  return <div className="memory-compression-setting">
    <div className="memory-compression-heading"><MemoryStick size={18} /><div>
      <strong>{t("settings.audio.memory.title")}</strong>
      <small>{t(`settings.audio.memory.${statusKey(memory)}`)}</small>
    </div></div>
    <div className="settings-inline-actions memory-compression-actions">
      <button type="button" className="secondary-button" aria-busy={memory.busy || undefined} disabled={memory.busy} onClick={memory.refresh}><RefreshCw size={15} />{t("settings.audio.memory.refresh")}</button>
      {memory.status?.supported && (!memory.status.elevated
        ? <button type="button" className="primary-button" disabled={memory.busy} onClick={memory.authorize}>{t("settings.audio.memory.authorize")}</button>
        : memory.status.enabled !== null && <button type="button" className="primary-button" disabled={memory.busy} aria-haspopup="dialog"
          onClick={() => memory.requestChange(!memory.status!.enabled)}>{t(`settings.audio.memory.${memory.status.enabled ? "disable" : "enable"}`)}</button>)}
    </div>
    {memory.status?.supported && !memory.status.elevated && <p className="settings-field-note">{t("settings.audio.memory.authorization")}</p>}
    {memory.status?.restart_required && <p className="settings-field-note">{t("settings.audio.memory.restart")}</p>}
    {memory.error && <InlineAlert tone="error" className="settings-validation-error">{memory.error}</InlineAlert>}
  </div>;
}

export function MemoryCompressionDialog({ memory }: { memory: Memory }) {
  const { t } = useTranslation();
  const open = Boolean(memory.dialog);
  const wasOpenRef = useRef(false);
  const focus = useRef<HTMLButtonElement | null>(null);
  if (open && !wasOpenRef.current) {
    focus.current = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  }
  wasOpenRef.current = open;
  const confirming = memory.dialog === "enable" || memory.dialog === "disable";
  const enable = memory.dialog === "enable";
  const title = t(confirming ? `settings.audio.memory.${enable ? "enableTitle" : "disableTitle"}` : "settings.audio.memory.title");
  return <ModalDialog open={open} label={title} saving={memory.changing} returnFocusRef={focus} autoFocus
    className="player-audio-start-dialog memory-compression-dialog" onClose={memory.close}>
    <div className="api-profile-editor">
      <div className="api-profile-editor-heading"><MemoryStick size={20} /><strong>{title}</strong></div>
      <div className="api-profile-editor-content player-audio-start-copy">
        {confirming ? <>
          <p>{t(`settings.audio.memory.${enable ? "enableImpact" : "disableImpact"}`)}</p>
          <p>{t("settings.audio.memory.confirmRestart")}</p>
        </> : <>
          <p role="status">{t(`settings.audio.memory.${statusKey(memory)}`)}</p>
          {memory.status?.restart_required && <p className="memory-compression-restart" role="status">{t("settings.audio.memory.restart")}</p>}
          {memory.status?.supported && !memory.status.elevated && <p>{t("settings.audio.memory.authorization")}</p>}
        </>}
        {memory.error && <InlineAlert tone="error" className="settings-validation-error">{memory.error}</InlineAlert>}
      </div>
      <div className="api-profile-editor-actions">
        {confirming ? <div className="settings-inline-actions">
          <button type="button" className="secondary-button" disabled={memory.changing} onClick={memory.cancelChange}>{t("common.cancel")}</button>
          <button type="button" className="primary-button" disabled={memory.busy} onClick={memory.confirmChange}>{t(`settings.audio.memory.${enable ? "confirmEnable" : "confirmDisable"}`)}</button>
        </div> : <>
          <button type="button" className="secondary-button" aria-busy={memory.busy || undefined} disabled={memory.busy} onClick={memory.refresh}><RefreshCw size={15} />{t("settings.audio.memory.refresh")}</button>
          <div className="settings-inline-actions">
            <button type="button" className="secondary-button" disabled={memory.changing} onClick={memory.close}>{t("common.close")}</button>
            {memory.status?.supported && !memory.status.elevated
              ? <button type="button" className="primary-button" disabled={memory.busy} onClick={memory.authorize}>{t("settings.audio.memory.authorize")}</button>
              : memory.status?.enabled !== null && memory.status?.enabled !== undefined && <button type="button" className="primary-button" disabled={memory.busy}
                onClick={() => memory.requestChange(!memory.status!.enabled)}>{t(`settings.audio.memory.${memory.status.enabled ? "disable" : "enable"}`)}</button>}
          </div>
        </>}
      </div>
    </div>
  </ModalDialog>;
}

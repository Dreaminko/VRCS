import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FlaskConical } from "lucide-react";
import { usePlatformCapabilities } from "../core-client/capabilities";
import { SettingsDialog } from "../settings/components/SettingsDialog";
import { playerAudioDisclaimer } from "./player-audio-disclaimer";
import { PLAYER_AUDIO_READING_MS } from "./usePlayerAudioStart";

export function PlayerAudioStartDialog({
  open = true,
  openedAt = 0,
  os,
  readOnly = false,
  onDecision,
}: {
  open?: boolean;
  openedAt?: number;
  os?: string;
  readOnly?: boolean;
  onDecision: (accepted: boolean) => void;
}) {
  const { t } = useTranslation();
  const capabilities = usePlatformCapabilities();
  const disclaimer = playerAudioDisclaimer(t, os ?? capabilities.desktop?.os ?? capabilities.core?.os);
  const [remaining, setRemaining] = useState(readOnly ? 0 : 3);
  const wasOpenRef = useRef(false);
  const focus = useRef<HTMLButtonElement | null>(null);
  if (open && !wasOpenRef.current) {
    focus.current = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  }
  wasOpenRef.current = open;
  const content = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    content.current?.focus();
    if (readOnly) {
      setRemaining(0);
      return;
    }
    const computeRemaining = () => Math.max(0, Math.ceil((PLAYER_AUDIO_READING_MS - (performance.now() - openedAt)) / 1_000));
    const initial = computeRemaining();
    setRemaining(initial);
    if (initial <= 0) return;
    const timer = window.setInterval(() => {
      const next = computeRemaining();
      setRemaining(next);
      if (next <= 0) window.clearInterval(timer);
    }, 100);
    return () => window.clearInterval(timer);
  }, [open, openedAt, readOnly]);
  const finish = (accepted: boolean) => {
    if (accepted && !readOnly && remaining > 0) return;
    onDecision(accepted);
  };
  return <SettingsDialog open={open} label={disclaimer.title} saving={false} returnFocusRef={focus}
    className="player-audio-start-dialog" onClose={() => finish(false)}>
    <div className="api-profile-editor">
      <div className="api-profile-editor-heading"><FlaskConical size={20} /><strong>{disclaimer.title}</strong></div>
      <div className="api-profile-editor-content player-audio-start-copy" tabIndex={0} ref={content}>
        <p>{disclaimer.intro}</p>
        {disclaimer.sections.map((section) => <section key={section.key}>
          <h3>{section.title}</h3>
          {section.paragraphs.map((paragraph, index) => <p key={index}>{paragraph}</p>)}
        </section>)}
      </div>
      <div className="api-profile-editor-actions">
        {!readOnly && <small role="status" aria-live="polite">{disclaimer.readingStatus(remaining)}</small>}
        <div className="settings-inline-actions">
          {readOnly ? (
            <button type="button" className="primary-button" onClick={() => finish(false)}>{t("common.close")}</button>
          ) : (
            <>
              <button type="button" className="secondary-button" onClick={() => finish(false)}>{t("common.cancel")}</button>
              <button type="button" className="primary-button" disabled={remaining > 0} onClick={() => finish(true)}>{disclaimer.confirm}</button>
            </>
          )}
        </div>
      </div>
    </div>
  </SettingsDialog>;
}

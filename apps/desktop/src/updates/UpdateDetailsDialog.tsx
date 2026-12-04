import { ExternalLink } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { SettingsDialog } from "../settings/components/SettingsDialog";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { openReleasePage } from "./app-updater";
import { UpdateDownloadProgress } from "./UpdateDownloadProgress";
import { ReleaseNotesLanguageSwitch, UpdateNotesMarkdown } from "./UpdateNotesMarkdown";
import {
  parseLocalizedReleaseNotes,
  resolveReleaseNotesLocale,
  resolveUpdateErrorKey,
} from "./update-notes";
import type { AppUpdaterState } from "./useAppUpdater";

export function UpdateDetailsDialog({
  updater,
  transcriptionRunning,
}: {
  updater: AppUpdaterState;
  transcriptionRunning: boolean;
}) {
  const { t, i18n } = useTranslation();
  const open = updater.detailsOpen && Boolean(updater.update);
  const wasOpenRef = useRef(false);
  const capturedFocusRef = useRef<HTMLButtonElement | null>(null);
  if (open && !wasOpenRef.current) {
    capturedFocusRef.current = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  }
  wasOpenRef.current = open;
  const contentRef = useRef<HTMLDivElement | null>(null);
  const [selectedLang, setSelectedLang] = useState<string | null>(null);

  const rawNotes = updater.update ? (updater.liveNotes ?? updater.update.notes ?? "") : "";
  const parsedNotes = useMemo(() => parseLocalizedReleaseNotes(rawNotes), [rawNotes]);

  useEffect(() => {
    setSelectedLang(null);
  }, [updater.detailsOpen, updater.update?.version, i18n.language]);

  const update = updater.update;
  const checking = updater.phase === "checking";
  const busy = updater.phase === "downloading" || updater.phase === "installing";
  const canInstall = updater.buildInfo?.canInstall ?? false;
  const defaultLang = resolveReleaseNotesLocale(parsedNotes, i18n.language);
  const activeLang = selectedLang && parsedNotes.sections.some((section) => section.code === selectedLang)
    ? selectedLang
    : defaultLang;
  const activeSection = parsedNotes.sections.find((section) => section.code === activeLang)
    ?? parsedNotes.sections[0]
    ?? null;
  const displayedNotes = activeSection?.markdown ?? "";
  const errorKey = resolveUpdateErrorKey(updater.errorCode);
  const isSkipped = update ? updater.skippedVersion === update.version : false;

  return (
    <SettingsDialog
      open={open}
      label={update ? t("updates.availableTitle", { version: update.version }) : ""}
      saving={busy}
      returnFocusRef={capturedFocusRef}
      className="update-details-dialog"
      autoFocus
      onClose={updater.closeDetails}
    >
      {update && (
        <div className="api-profile-editor">
        <div className="api-profile-editor-heading update-details-heading">
          <div className="update-details-title-row">
            <span className={`update-channel-badge ${update.channel}`}>
              {t(`updates.channel.${update.channel}`)}
            </span>
            <strong>
              {t("updates.availableTitle", { version: update.version })}
            </strong>
          </div>
          <div className="update-details-meta">
            <span>
              {t("updates.versionTransition", {
                current: update.currentVersion,
                next: update.version,
              })}
            </span>
            <button
              className="update-inline-link"
              type="button"
              onClick={() => void openReleasePage(update.releaseUrl)}
            >
              <ExternalLink size={12} aria-hidden="true" />
              {t("updates.viewOnGitHub")}
            </button>
            <ReleaseNotesLanguageSwitch
              sections={parsedNotes.sections}
              activeCode={activeLang}
              ariaLabel={t("updates.notesLanguage")}
              onSelect={(code) => {
                setSelectedLang(code);
                if (contentRef.current) contentRef.current.scrollTop = 0;
              }}
            />
          </div>
        </div>

        <div ref={contentRef} className="api-profile-editor-content update-details-content">
          {displayedNotes ? (
            <UpdateNotesMarkdown>{displayedNotes}</UpdateNotesMarkdown>
          ) : updater.liveNotesLoading ? (
            <p className="update-details-empty">{t("updates.loadingNotes")}</p>
          ) : (
            <p className="update-details-empty">{t("updates.noNotes")}</p>
          )}

          <UpdateDownloadProgress updater={updater} />

          {canInstall && transcriptionRunning && !busy && (
            <InlineAlert tone="warning" compact role="status" className="update-details-warning">
              {t("updates.stopTranscriptionFirst")}
            </InlineAlert>
          )}

          {canInstall && !transcriptionRunning && !busy && (
            <p className="update-details-hint">{t("updates.restartNotice")}</p>
          )}

          {updater.phase === "error" && (
            <InlineAlert tone="error" compact className="update-details-error">
              <div className="update-notice-error-row">
                <span>{t(`updates.errors.${errorKey}`)}</span>
                <button
                  className="update-inline-link"
                  type="button"
                  onClick={() => void openReleasePage(update.releaseUrl)}
                >
                  <ExternalLink size={12} aria-hidden="true" />
                  {t("updates.manualDownloadHint")}
                </button>
              </div>
            </InlineAlert>
          )}
        </div>

        <div className="api-profile-editor-actions">
          <div>
            {isSkipped ? (
              <span className="update-details-skipped-label">{t("updates.versionSkipped")}</span>
            ) : !busy ? (
              <button
                className="secondary-button"
                type="button"
                disabled={updater.preferenceSaving}
                onClick={() => void updater.skipCurrentUpdate()}
              >
                {t("updates.skipVersion")}
              </button>
            ) : null}
          </div>
          <div className="settings-inline-actions">
            {!busy && (
              <button className="secondary-button" type="button" onClick={updater.closeDetails}>
                {t("updates.later")}
              </button>
            )}
            <button
              className="primary-button"
              type="button"
              disabled={checking || busy || updater.preferenceSaving || (canInstall && transcriptionRunning)}
              onClick={() => void (updater.phase === "error"
                ? updater.retry()
                : canInstall
                  ? updater.install()
                  : openReleasePage(update.releaseUrl))}
            >
              {t(updater.phase === "error"
                ? "common.retry"
                : canInstall
                  ? "updates.downloadAndInstall"
                  : "updates.openReleasePage")}
            </button>
          </div>
        </div>
        </div>
      )}
    </SettingsDialog>
  );
}

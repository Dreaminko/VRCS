import { ExternalLink, FileText, RefreshCw } from "lucide-react";
import { lazy, Suspense, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useTimeFormat } from "../shared/useTimeFormat";
import { createLazyModuleLoader } from "../shared/lazy-module";
import { PreferenceToggle } from "../shared/ui/FormControls";
import { InlineAlert } from "../shared/ui/InlineAlert";
import {
  isDevelopmentBuild,
  openReleasePage,
  resolveManualUpdatesKey,
  resolveUpdateStatusKey,
} from "./app-updater";
import { UpdateDownloadProgress } from "./UpdateDownloadProgress";
import {
  formatLastCheckedTime,
  isNightlyVersion,
  resolveUpdateErrorKey,
} from "./update-notes";
import type { AppUpdaterState } from "./useAppUpdater";

const loadChangelogDialog = createLazyModuleLoader(() => import("./ChangelogDialog"));
const ChangelogDialog = lazy(() => loadChangelogDialog().then(
  ({ ChangelogDialog }) => ({ default: ChangelogDialog }),
));

export function SoftwareUpdateSettings({
  updater,
  transcriptionRunning = false,
}: {
  updater: AppUpdaterState;
  transcriptionRunning?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const { timeFormatPreference } = useTimeFormat();
  const [changelogOpen, setChangelogOpen] = useState(false);
  const [changelogRequested, setChangelogRequested] = useState(false);
  const changelogButtonRef = useRef<HTMLButtonElement | null>(null);
  const busy = updater.preferenceSaving || updater.phase === "checking"
    || updater.phase === "downloading"
    || updater.phase === "installing";
  const statusKey = resolveUpdateStatusKey(updater.phase, updater.buildInfo, updater.errorCode);
  const manualUpdatesKey = resolveManualUpdatesKey(updater.buildInfo);
  const canInstall = updater.buildInfo?.canInstall ?? false;
  const currentIsNightly = isNightlyVersion(updater.buildInfo?.version);
  const lastCheckedText = formatLastCheckedTime(updater.lastCheckedAt, i18n.language, timeFormatPreference);
  const available = updater.update;
  const isSkipped = Boolean(available && updater.skippedVersion === available.version);

  return (
    <section className="system-settings-group software-update-settings" aria-labelledby="software-update-title">
      <div className="section-heading">
        <div><RefreshCw size={18} /><h3 id="software-update-title">{t("updates.title")}</h3></div>
      </div>

      <div className="software-update-summary">
        <div>
          <div className="software-update-version-row">
            <strong>{t("updates.currentVersion", { version: updater.buildInfo?.version ?? "—" })}</strong>
            {currentIsNightly && (
              <span className="update-channel-badge nightly">{t("updates.channel.nightly")}</span>
            )}
          </div>
          <small>
            {t(`updates.variant.${updater.buildInfo?.variant ?? "standard"}`)}
            {lastCheckedText ? ` · ${t("updates.lastChecked", { time: lastCheckedText })}` : ""}
          </small>
          {updater.phase === "error" ? (
            <InlineAlert tone="error" compact>
              {t(statusKey, {
                version: available?.version,
                channel: available ? t(`updates.channel.${available.channel}`) : undefined,
              })}
            </InlineAlert>
          ) : (
            <p>{t(statusKey, {
              version: available?.version,
              channel: available ? t(`updates.channel.${available.channel}`) : undefined,
            })}</p>
          )}
          {manualUpdatesKey && (
            <p role="status">{t(manualUpdatesKey)}</p>
          )}
        </div>
        <div className="software-update-summary-actions">
          <button
            ref={changelogButtonRef}
            className="secondary-button"
            type="button"
            onClick={() => {
              setChangelogRequested(true);
              setChangelogOpen(true);
            }}
          >
            <FileText size={15} />
            {t("updates.changelog")}
          </button>
          {updater.buildInfo?.os === "macos" && !canInstall && !available && !isDevelopmentBuild(updater.buildInfo) && (
            <button
              className="secondary-button"
              type="button"
              onClick={() => void openReleasePage()}
            >
              <ExternalLink size={15} aria-hidden="true" />
              {t("updates.openReleasePage")}
            </button>
          )}
          <button
            className="secondary-button"
            type="button"
            aria-busy={updater.phase === "checking" || undefined}
            disabled={busy || !updater.buildInfo?.updaterAvailable}
            onClick={() => void updater.check(true)}
          >
            <RefreshCw className={updater.phase === "checking" ? "spin" : ""} size={15} />
            {t("updates.checkNow")}
          </button>
        </div>
      </div>

      {available && (
        <div className="software-update-available">
          <div className="software-update-available-header">
            <div className="software-update-available-title">
              <span className={`update-channel-badge ${available.channel}`}>
                {t(`updates.channel.${available.channel}`)}
              </span>
              <strong>
                {t("updates.versionTransition", {
                  current: available.currentVersion,
                  next: available.version,
                })}
              </strong>
              {isSkipped && (
                <span className="software-update-skipped-pill">{t("updates.versionSkipped")}</span>
              )}
            </div>
          </div>

          <UpdateDownloadProgress updater={updater} />

          {canInstall && transcriptionRunning && updater.phase !== "downloading" && updater.phase !== "installing" && (
            <small className="software-update-warning">{t("updates.stopTranscriptionFirst")}</small>
          )}

          <div className="software-update-available-actions">
            <button
              className="primary-button"
              type="button"
              disabled={busy || (canInstall && transcriptionRunning)}
              onClick={() => void (updater.phase === "error"
                ? updater.retry()
                : canInstall
                  ? updater.install()
                  : openReleasePage(available.releaseUrl))}
            >
              {t(updater.phase === "error"
                ? "common.retry"
                : canInstall
                  ? "updates.downloadAndInstall"
                  : "updates.openReleasePage")}
            </button>
            <button
              className="secondary-button"
              type="button"
              onClick={updater.openDetails}
            >
              {t("updates.viewDetails")}
            </button>
            {canInstall && (
              <button
                className="update-inline-link"
                type="button"
                onClick={() => void openReleasePage(available.releaseUrl)}
              >
                <ExternalLink size={12} aria-hidden="true" />
                {t("updates.viewOnGitHub")}
              </button>
            )}
          </div>
        </div>
      )}

      <div className="settings-toggle-list">
        <PreferenceToggle
          title={t("updates.automaticChecks")}
          checked={updater.automaticChecks}
          disabled={!updater.buildInfo?.updaterAvailable || !updater.preferenceReady || busy}
          onChange={(enabled) => void updater.setAutomaticChecks(enabled)}
        />
        {updater.buildInfo?.os !== "linux" && updater.buildInfo?.os !== "macos" && (
          <>
            <PreferenceToggle
              title={t("updates.receiveNightlyUpdates")}
              description={t("updates.nightlyDescription")}
              checked={updater.receiveNightlyUpdates}
              disabled={!updater.buildInfo?.updaterAvailable || !updater.preferenceReady || busy}
              onChange={(enabled) => void updater.setReceiveNightlyUpdates(enabled)}
            />
            {currentIsNightly && !updater.receiveNightlyUpdates && (
              <p className="software-update-nightly-note">{t("updates.nightlyWaitStableHint")}</p>
            )}
          </>
        )}
      </div>
      {updater.preferenceError && (
        <InlineAlert tone="error" compact>
          {t(`updates.errors.${resolveUpdateErrorKey(updater.preferenceError)}`)}
        </InlineAlert>
      )}
      {changelogRequested && (
        <Suspense fallback={null}>
          <ChangelogDialog
            open={changelogOpen}
            updater={updater}
            returnFocusRef={changelogButtonRef}
            onClose={() => setChangelogOpen(false)}
          />
        </Suspense>
      )}
    </section>
  );
}

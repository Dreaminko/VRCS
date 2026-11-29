import { ExternalLink } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { SettingsDialog } from "../settings/components/SettingsDialog";
import { DropdownField, type DropdownOption } from "../shared/ui/DropdownField";
import { fetchGitHubReleases, openReleasePage } from "./app-updater";
import { BUNDLED_CHANGELOG_ENTRIES } from "./bundled-changelog";
import { ReleaseNotesLanguageSwitch, UpdateNotesMarkdown } from "./UpdateNotesMarkdown";
import {
  formatPublishDate,
  mergeChangelogEntries,
  parseLocalizedReleaseNotes,
  resolveReleaseNotesLocale,
  type ChangelogVersionEntry,
} from "./update-notes";
import type { AppUpdaterState } from "./useAppUpdater";

let cachedRemoteReleases: ChangelogVersionEntry[] | null = null;

export function ChangelogDialog({
  open,
  updater,
  returnFocusRef,
  onClose,
}: {
  open: boolean;
  updater: AppUpdaterState;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const contentRef = useRef<HTMLDivElement | null>(null);
  const [selectedVersion, setSelectedVersion] = useState<string | null>(null);
  const [selectedLang, setSelectedLang] = useState<string | null>(null);
  const wasOpenRef = useRef(false);
  const [remoteReleases, setRemoteReleases] = useState<ChangelogVersionEntry[] | null>(
    () => cachedRemoteReleases,
  );
  const [loadingRemote, setLoadingRemote] = useState(false);

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      setSelectedVersion(null);
      setSelectedLang(null);
    }
    wasOpenRef.current = open;
  }, [open]);

  useEffect(() => {
    setSelectedLang(null);
  }, [i18n.language]);

  useEffect(() => {
    if (!open || cachedRemoteReleases !== null) return;
    const controller = new AbortController();
    setLoadingRemote(true);
    void fetchGitHubReleases(controller.signal)
      .then((releases) => {
        if (controller.signal.aborted || releases === null) return;
        cachedRemoteReleases = releases;
        setRemoteReleases(releases);
      })
      .finally(() => {
        if (!controller.signal.aborted) {
          setLoadingRemote(false);
        }
      });
    return () => {
      controller.abort();
    };
  }, [open]);

  const currentVersion = updater.buildInfo?.version?.trim() || null;

  const entries = useMemo(() => mergeChangelogEntries({
    bundled: BUNDLED_CHANGELOG_ENTRIES,
    remote: remoteReleases,
    availableUpdate: updater.update
      ? {
          version: updater.update.version,
          notes: updater.liveNotes ?? updater.update.notes,
          publishedAt: updater.update.publishedAt,
          channel: updater.update.channel,
          releaseUrl: updater.update.releaseUrl,
        }
      : null,
    currentVersion,
    includeNightly: updater.receiveNightlyUpdates,
  }), [currentVersion, remoteReleases, updater.liveNotes, updater.receiveNightlyUpdates, updater.update]);

  const defaultVersion = useMemo(() => {
    if (currentVersion) {
      const currentEntry = entries.find((entry) => entry.version === currentVersion);
      if (currentEntry) return currentEntry.version;
    }
    return entries[0]?.version ?? null;
  }, [currentVersion, entries]);

  const activeEntry = useMemo(
    () => (selectedVersion ? entries.find((entry) => entry.version === selectedVersion) : undefined)
      ?? (defaultVersion ? entries.find((entry) => entry.version === defaultVersion) : undefined)
      ?? entries[0]
      ?? null,
    [defaultVersion, entries, selectedVersion],
  );

  const parsedNotes = useMemo(
    () => parseLocalizedReleaseNotes(activeEntry?.notes ?? ""),
    [activeEntry?.notes],
  );

  const versionOptions = useMemo<DropdownOption[]>(() => {
    const currentBadge = t("updates.currentBadge");
    return entries.map((entry) => {
      const dateText = formatPublishDate(entry.publishedAt, i18n.language);
      const isCurrent = Boolean(currentVersion && entry.version === currentVersion);
      const parts = [dateText, isCurrent ? currentBadge : null].filter(Boolean);
      return {
        value: entry.version,
        label: `v${entry.version}`,
        description: parts.length > 0 ? parts.join(" · ") : undefined,
      };
    });
  }, [currentVersion, entries, i18n.language, t]);

  const defaultLang = resolveReleaseNotesLocale(parsedNotes, i18n.language);
  const activeLang = selectedLang && parsedNotes.sections.some((section) => section.code === selectedLang)
    ? selectedLang
    : defaultLang;
  const activeSection = parsedNotes.sections.find((section) => section.code === activeLang)
    ?? parsedNotes.sections[0]
    ?? null;
  const displayedNotes = activeSection?.markdown ?? "";
  const publishedDate = formatPublishDate(activeEntry?.publishedAt, i18n.language);
  const isCurrentEntry = Boolean(activeEntry && currentVersion && activeEntry.version === currentVersion);

  return (
    <SettingsDialog
      open={open}
      label={t("updates.changelog")}
      saving={false}
      returnFocusRef={returnFocusRef}
      className="update-details-dialog changelog-dialog"
      autoFocus
      onClose={onClose}
    >
      <div className="api-profile-editor">
        <div className="api-profile-editor-heading update-details-heading">
          <div className="update-details-title-row">
            <strong>{t("updates.changelog")}</strong>
            {activeEntry && (
              <span className={`update-channel-badge ${activeEntry.channel}`}>
                {t(`updates.channel.${activeEntry.channel}`)}
              </span>
            )}
            {isCurrentEntry && (
              <span className="changelog-current-pill">{t("updates.currentBadge")}</span>
            )}
          </div>
          <div className="update-details-meta changelog-dialog-toolbar">
            {entries.length > 1 ? (
              <div className="changelog-version-picker">
                <DropdownField
                  label={t("updates.selectVersion")}
                  value={activeEntry?.version ?? ""}
                  options={versionOptions}
                  compact
                  floating
                  floatingLayer="dialog"
                  onChange={(nextVersion) => {
                    setSelectedVersion(nextVersion);
                    if (contentRef.current) contentRef.current.scrollTop = 0;
                  }}
                />
              </div>
            ) : activeEntry ? (
              <span>{`v${activeEntry.version}`}</span>
            ) : null}
            {publishedDate && <span className="changelog-date">{publishedDate}</span>}
            {activeEntry && (
              <button
                className="update-inline-link"
                type="button"
                onClick={() => void openReleasePage(activeEntry.releaseUrl)}
              >
                <ExternalLink size={12} aria-hidden="true" />
                {t("updates.viewOnGitHub")}
              </button>
            )}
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
          ) : loadingRemote ? (
            <p className="update-details-empty">{t("updates.loadingNotes")}</p>
          ) : (
            <p className="update-details-empty">{t("updates.noNotes")}</p>
          )}
        </div>
      </div>
    </SettingsDialog>
  );
}

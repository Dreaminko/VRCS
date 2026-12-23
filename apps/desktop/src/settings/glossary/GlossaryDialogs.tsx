import { useEffect, useMemo, useRef, useState, type ChangeEvent, type RefObject } from "react";
import { BookOpen, Search, SearchX } from "lucide-react";
import { useTranslation } from "react-i18next";

import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { localizedLanguageName } from "../../translation/translation-languages";
import type { GlossaryEntry, GlossaryEntryOmission } from "../types";
import { SettingsDialog } from "../../shared/ui/SettingsDialog";
import { GlossaryEntryTable } from "./GlossaryEntryTable";
import { isKeepOriginalEntry } from "./glossary-entry-table";
import {
  GLOSSARY_CATEGORIES,
  characterCount,
  MAX_GLOSSARY_NAME_LENGTH,
  MAX_GLOSSARY_URL_LENGTH,
  glossaryEntryDraft,
  glossaryEntryValue,
  mergeImportedGlossaryEntries,
  parsePublicGlossaryFile,
  validateEntries,
  type GlossaryImportMode,
  type LocalGlossaryDraft,
  type SubscriptionGlossaryDraft,
} from "./glossary-utils";

interface PendingGlossaryImport {
  name?: string;
  entries: GlossaryEntry[];
}

export interface SubscriptionPreviewState {
  name: string;
  url: string;
  entries: GlossaryEntry[];
  omitted: GlossaryEntryOmission[];
}

export function LocalGlossaryDialog({
  open = true,
  draft,
  targetLanguages = ["zh-Hans"],
  saving,
  error,
  returnFocusRef,
  onChange,
  onError,
  onSave,
  onClose,
}: {
  open?: boolean;
  draft: LocalGlossaryDraft | null;
  targetLanguages?: string[];
  saving: boolean;
  error: string;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onChange: (draft: LocalGlossaryDraft) => void;
  onError: (error: string) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [pendingImport, setPendingImport] = useState<PendingGlossaryImport | null>(null);
  const [importNotice, setImportNotice] = useState("");
  const isOpen = open && Boolean(draft);
  const wasOpenRef = useRef(false);
  const initialSnapshotRef = useRef("");
  if (isOpen && !wasOpenRef.current && draft) {
    initialSnapshotRef.current = JSON.stringify({
      name: draft.name,
      entries: draft.entries.map(glossaryEntryValue),
    });
  }
  wasOpenRef.current = isOpen;

  useEffect(() => {
    if (!isOpen) {
      setPendingImport(null);
      setImportNotice("");
    }
  }, [isOpen]);

  const dirty = draft ? initialSnapshotRef.current !== JSON.stringify({
    name: draft.name,
    entries: draft.entries.map(glossaryEntryValue),
  }) : false;
  const entryValidationError = draft ? validateEntries(draft.entries, t) : "";

  const applyImport = (incoming: PendingGlossaryImport, mode: GlossaryImportMode) => {
    if (!draft) return;
    const result = mergeImportedGlossaryEntries(
      draft.entries.map(glossaryEntryValue),
      incoming.entries,
      mode,
    );
    onChange({
      ...draft,
      name: mode === "replace" ? (incoming.name || draft.name) : (draft.name.trim() ? draft.name : (incoming.name || draft.name)),
      entries: result.entries.length ? result.entries.map(glossaryEntryDraft) : [glossaryEntryDraft()],
    });
    setPendingImport(null);
    setImportNotice(
      mode === "replace"
        ? t("settings.glossary.importSummaryReplace", { count: result.added })
        : t("settings.glossary.importSummaryMerge", {
            added: result.added,
            overwritten: result.overwritten,
            skipped: result.skipped,
          }),
    );
  };

  const importJson = async (event: ChangeEvent<HTMLInputElement>) => {
    if (!draft) return;
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setImportNotice("");
    try {
      let value: unknown;
      try {
        value = JSON.parse(await file.text()) as unknown;
      } catch {
        onError(t("settings.glossary.glossaryValidation.importInvalid"));
        return;
      }
      const parsed = parsePublicGlossaryFile(value);
      if (!parsed) {
        onError(t("settings.glossary.glossaryValidation.importInvalid"));
        return;
      }
      const importedName = parsed.name?.trim();
      if (importedName && characterCount(importedName) > MAX_GLOSSARY_NAME_LENGTH) {
        onError(t("settings.glossary.glossaryValidation.nameTooLong"));
        return;
      }
      const validationError = validateEntries(parsed.entries, t);
      if (validationError) {
        onError(validationError);
        return;
      }
      const hasExistingEntries = draft.entries.some((entry) => entry.source.trim().length > 0);
      if (!hasExistingEntries) {
        applyImport({ name: importedName, entries: parsed.entries }, "replace");
        return;
      }
      setPendingImport({ name: importedName, entries: parsed.entries });
    } catch {
      onError(t("settings.glossary.glossaryValidation.importInvalid"));
    }
  };

  return (
    <SettingsDialog
      open={isOpen}
      label={t(draft?.id ? "settings.glossary.editGlossary" : "settings.glossary.addGlossary")}
      saving={saving}
      dirty={dirty}
      discardConfirm={{
        title: t("settings.glossary.table.discardChanges"),
        message: t("settings.glossary.table.confirmDiscardChanges"),
        confirmLabel: t("settings.glossary.table.discardChanges"),
      }}
      returnFocusRef={returnFocusRef}
      className="glossary-dialog glossary-local-dialog"
      autoFocus
      onClose={onClose}
    >
      {({ requestClose }) => draft && (
      <form
        className="api-profile-editor glossary-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSave();
        }}
      >
        <div className="api-profile-editor-heading">
          <strong>{t(draft.id ? "settings.glossary.editGlossary" : "settings.glossary.addGlossary")}</strong>
        </div>
        <div className="api-profile-editor-content" data-floating-boundary>
          <label className="field cloud-text-field">
            <span>{t("settings.glossary.glossaryName")}</span>
            <input
              maxLength={MAX_GLOSSARY_NAME_LENGTH}
              value={draft.name}
              disabled={saving}
              placeholder={t("settings.glossary.glossaryNamePlaceholder")}
              onChange={(event) => onChange({ ...draft, name: event.target.value })}
            />
          </label>
          <input
            className="glossary-file-input"
            ref={fileInputRef}
            type="file"
            accept="application/json,.json"
            disabled={saving}
            onChange={(event) => void importJson(event)}
          />
          {pendingImport && (
            <div className="glossary-import-mode-bar" role="region" aria-label={t("settings.glossary.importModeTitle")}>
              <span>{t("settings.glossary.importModePrompt", { count: pendingImport.entries.length })}</span>
              <div className="glossary-import-mode-actions">
                <button
                  className="primary-button"
                  type="button"
                  disabled={saving}
                  onClick={() => applyImport(pendingImport, "merge_skip")}
                >
                  {t("settings.glossary.importModeMergeSkip")}
                </button>
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving}
                  onClick={() => applyImport(pendingImport, "merge_overwrite")}
                >
                  {t("settings.glossary.importModeMergeOverwrite")}
                </button>
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving}
                  onClick={() => applyImport(pendingImport, "replace")}
                >
                  {t("settings.glossary.importModeReplace")}
                </button>
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving}
                  onClick={() => setPendingImport(null)}
                >
                  {t("common.cancel")}
                </button>
              </div>
            </div>
          )}
          {importNotice && (
            <InlineAlert tone="info" compact onClose={() => setImportNotice("")}>
              {importNotice}
            </InlineAlert>
          )}
          <GlossaryEntryTable
            entries={draft.entries}
            targetLanguages={targetLanguages}
            fileInputRef={fileInputRef}
            saving={saving}
            showValidation={Boolean(error && error === entryValidationError)}
            onChange={(entries) => onChange({ ...draft, entries })}
          />
          {error && (
            <InlineAlert tone="error" compact className="glossary-dialog-error api-model-catalog-error">
              {error}
            </InlineAlert>
          )}
        </div>
        <div className="api-profile-editor-actions">
          <div />
          <div className="settings-inline-actions">
            <button className="secondary-button" type="button" disabled={saving} onClick={requestClose}>
              {t("common.cancel")}
            </button>
            <button className="primary-button" type="submit" disabled={saving}>
              {saving ? t("common.loading") : t("common.save")}
            </button>
          </div>
        </div>
      </form>
      )}
    </SettingsDialog>
  );
}

export function SubscriptionPreviewDialog({
  open = true,
  preview,
  returnFocusRef,
  onClose,
}: {
  open?: boolean;
  preview: SubscriptionPreviewState | null;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}) {
  const { i18n, t } = useTranslation();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string>("all");
  const [omittedOnly, setOmittedOnly] = useState(false);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setCategory("all");
      setOmittedOnly(false);
    }
  }, [open]);

  const omissionByIndex = useMemo(
    () => new Map((preview?.omitted ?? []).map((item) => [item.index, item])),
    [preview],
  );

  const categoryOptions = useMemo<DropdownOption[]>(() => [
    { value: "all", label: t("settings.glossary.table.allCategories") },
    ...GLOSSARY_CATEGORIES.map((value) => ({
      value,
      label: t(`settings.glossary.glossaryCategories.${value}`),
    })),
  ], [t]);

  const rows = useMemo(() => {
    if (!preview) return [];
    const q = query.trim().toLowerCase();
    return preview.entries
      .map((entry, index) => ({
        entry,
        index,
        omission: omissionByIndex.get(index),
      }))
      .filter(({ entry, omission }) => {
        if (category !== "all" && entry.category !== category) return false;
        if (omittedOnly && !omission) return false;
        if (!q) return true;
        return entry.source.toLowerCase().includes(q)
          || (entry.target ?? "").toLowerCase().includes(q)
          || Object.values(entry.targets ?? {}).some((v) => v.toLowerCase().includes(q))
          || (entry.aliases ?? []).some((a) => a.toLowerCase().includes(q))
          || (entry.note ?? "").toLowerCase().includes(q);
      });
  }, [category, omittedOnly, omissionByIndex, preview, query]);

  return (
    <SettingsDialog
      open={open && Boolean(preview)}
      label={preview?.name ?? t("settings.glossary.previewTitle")}
      saving={false}
      returnFocusRef={returnFocusRef}
      className="glossary-dialog glossary-local-dialog"
      autoFocus
      onClose={onClose}
    >
      {preview && (
        <div className="api-profile-editor glossary-dialog-form">
          <div className="api-profile-editor-heading glossary-preview-heading">
            <strong>{preview.name}</strong>
            <small>{preview.url}</small>
          </div>
          <div className="api-profile-editor-content" data-floating-boundary>
            <div className="glossary-entry-toolbar">
              <div className="glossary-entry-search">
                <Search size={14} aria-hidden="true" />
                <input
                  type="search"
                  value={query}
                  aria-label={t("settings.glossary.table.search")}
                  placeholder={t("settings.glossary.table.searchPlaceholder")}
                  onChange={(event) => setQuery(event.target.value)}
                />
              </div>
              <DropdownField
                compact
                floating
                floatingLayer="dialog"
                label={t("settings.glossary.glossaryCategory")}
                value={category}
                options={categoryOptions}
                onChange={setCategory}
              />
              {preview.omitted.length > 0 && (
                <button
                  className={omittedOnly ? "primary-button" : "secondary-button"}
                  type="button"
                  aria-pressed={omittedOnly}
                  onClick={() => setOmittedOnly((current) => !current)}
                >
                  {t("settings.glossary.previewOmittedOnly", { count: preview.omitted.length })}
                </button>
              )}
            </div>

            <div className="glossary-entry-table-scroll glossary-preview-table-scroll">
              <table className="glossary-entry-table glossary-preview-table">
                <thead>
                  <tr>
                    <th className="glossary-entry-position-cell" scope="col">#</th>
                    <th scope="col">{t("settings.glossary.glossarySource")}</th>
                    <th scope="col">{t("settings.glossary.previewTargets")}</th>
                    <th className="glossary-entry-category-cell" scope="col">{t("settings.glossary.glossaryCategory")}</th>
                    <th scope="col">{t("settings.glossary.previewStatus")}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map(({ entry, index, omission }) => {
                    const keepOriginal = isKeepOriginalEntry(entry);
                    const targetPairs = Object.entries(entry.targets ?? {});
                    const statusText = omission?.reason === "shadowed"
                      ? t("settings.glossary.previewShadowedBy", {
                          source: omission.shadowed_by ?? "",
                        })
                      : omission?.reason === "limit"
                        ? t("settings.glossary.previewOverLimit")
                        : t("settings.glossary.previewActive");
                    return (
                      <tr key={`${index}-${entry.source}`} className={omission ? "omitted" : undefined}>
                        <th className="glossary-entry-position-cell" scope="row">{index + 1}</th>
                        <td>
                          <div className="glossary-preview-source">
                            <span>{entry.source}</span>
                            {entry.aliases?.length ? (
                              <small>{entry.aliases.join(", ")}</small>
                            ) : null}
                            {entry.note ? <small>{entry.note}</small> : null}
                          </div>
                        </td>
                        <td>
                          <div className="glossary-preview-targets">
                            {targetPairs.length > 0 ? (
                              targetPairs.map(([lang, value]) => (
                                <span className="glossary-preview-tag" key={lang}>
                                  <strong>{localizedLanguageName(lang, i18n.language)}</strong>: {value}
                                </span>
                              ))
                            ) : entry.target ? (
                              <span>{entry.target}</span>
                            ) : keepOriginal ? (
                              <span className="glossary-preview-tag">{t("settings.glossary.keepOriginal")}</span>
                            ) : (
                              <span>-</span>
                            )}
                          </div>
                        </td>
                        <td>{t(`settings.glossary.glossaryCategories.${entry.category}`)}</td>
                        <td>
                          <span className={`glossary-status ${omission ? "error" : "ready"}`}>
                            {statusText}
                          </span>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              {rows.length === 0 && (
                <div className="glossary-dialog-empty">
                  {preview.entries.length ? <SearchX size={18} aria-hidden="true" /> : <BookOpen size={18} aria-hidden="true" />}
                  <span>
                    {preview.entries.length
                      ? t("settings.glossary.table.noMatchingEntries")
                      : t("settings.glossary.noGlossaryEntries")}
                  </span>
                </div>
              )}
            </div>
            <div className="glossary-entry-statusbar">
              <span>{t("settings.glossary.table.visibleCount", { visible: rows.length, total: preview.entries.length })}</span>
              {preview.omitted.length > 0 && (
                <small>{t("settings.glossary.glossaryEntriesOmitted", { count: preview.omitted.length })}</small>
              )}
            </div>
          </div>
          <div className="api-profile-editor-actions">
            <div />
            <div className="settings-inline-actions">
              <button className="primary-button" type="button" onClick={onClose}>
                {t("common.close")}
              </button>
            </div>
          </div>
        </div>
      )}
    </SettingsDialog>
  );
}

export function SubscriptionGlossaryDialog({
  open = true,
  draft,
  saving,
  error,
  returnFocusRef,
  onChange,
  onSave,
  onClose,
}: {
  open?: boolean;
  draft: SubscriptionGlossaryDraft | null;
  saving: boolean;
  error: string;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onChange: (draft: SubscriptionGlossaryDraft) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const isOpen = open && Boolean(draft);
  const wasOpenRef = useRef(false);
  const initialSnapshotRef = useRef("");
  if (isOpen && !wasOpenRef.current && draft) {
    initialSnapshotRef.current = JSON.stringify({
      url: draft.url,
      displayName: draft.displayName,
    });
  }
  wasOpenRef.current = isOpen;

  const dirty = draft
    ? initialSnapshotRef.current !== JSON.stringify({
        url: draft.url,
        displayName: draft.displayName,
      })
    : false;

  return (
    <SettingsDialog
      open={isOpen}
      label={t(draft?.id ? "settings.glossary.editSubscription" : "settings.glossary.addSubscription")}
      saving={saving}
      dirty={dirty}
      returnFocusRef={returnFocusRef}
      className="glossary-dialog"
      autoFocus
      onClose={onClose}
    >
      {({ requestClose }) => draft && (
      <form
        className="api-profile-editor glossary-dialog-form glossary-subscription-dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSave();
        }}
      >
        <div className="api-profile-editor-heading">
          <strong>{t(draft.id ? "settings.glossary.editSubscription" : "settings.glossary.addSubscription")}</strong>
        </div>
        <div className="api-profile-editor-content">
          <label className="field cloud-text-field">
            <span>{t("settings.glossary.glossaryUrl")}</span>
            <input
              type="url"
              maxLength={MAX_GLOSSARY_URL_LENGTH}
              value={draft.url}
              disabled={saving}
              spellCheck={false}
              placeholder="https://example.com/glossary.json"
              onChange={(event) => onChange({ ...draft, url: event.target.value })}
            />
          </label>
          <label className="field cloud-text-field">
            <span>{t("settings.glossary.glossaryDisplayName")}</span>
            <input
              maxLength={MAX_GLOSSARY_NAME_LENGTH}
              value={draft.displayName}
              disabled={saving}
              placeholder={t("settings.glossary.glossaryDisplayNamePlaceholder")}
              onChange={(event) => onChange({ ...draft, displayName: event.target.value })}
            />
          </label>
          {error && (
            <InlineAlert tone="error" compact className="glossary-dialog-error api-model-catalog-error">
              {error}
            </InlineAlert>
          )}
        </div>
        <div className="api-profile-editor-actions">
          <div />
          <div className="settings-inline-actions">
            <button className="secondary-button" type="button" disabled={saving} onClick={requestClose}>
              {t("common.cancel")}
            </button>
            <button className="primary-button" type="submit" disabled={saving}>
              {saving ? t("common.loading") : t("common.save")}
            </button>
          </div>
        </div>
      </form>
      )}
    </SettingsDialog>
  );
}

import { useEffect, useRef, useState, type ChangeEvent, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { ConfirmDialog } from "../../app/components/ConfirmDialog";
import { SettingsDialog } from "../components/SettingsDialog";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { GlossaryEntryTable } from "./GlossaryEntryTable";
import {
  characterCount,
  MAX_GLOSSARY_NAME_LENGTH,
  MAX_GLOSSARY_URL_LENGTH,
  glossaryEntryDraft,
  glossaryEntryValue,
  parsePublicGlossaryFile,
  validateEntries,
  type LocalGlossaryDraft,
  type SubscriptionGlossaryDraft,
} from "./glossary-utils";

export function LocalGlossaryDialog({
  open = true,
  draft,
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
  const [confirmDiscard, setConfirmDiscard] = useState(false);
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
    if (!isOpen) setConfirmDiscard(false);
  }, [isOpen]);

  const dirty = draft ? initialSnapshotRef.current !== JSON.stringify({
    name: draft.name,
    entries: draft.entries.map(glossaryEntryValue),
  }) : false;
  const entryValidationError = draft ? validateEntries(draft.entries, t) : "";

  const requestClose = () => {
    if (dirty) {
      setConfirmDiscard(true);
      return;
    }
    onClose();
  };

  const importJson = async (event: ChangeEvent<HTMLInputElement>) => {
    if (!draft) return;
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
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
      onChange({
        ...draft,
        name: importedName || draft.name,
        entries: parsed.entries.map(glossaryEntryDraft),
      });
    } catch {
      onError(t("settings.glossary.glossaryValidation.importInvalid"));
    }
  };

  return (
    <>
    <SettingsDialog
      open={isOpen}
      label={t(draft?.id ? "settings.glossary.editGlossary" : "settings.glossary.addGlossary")}
      saving={saving}
      returnFocusRef={returnFocusRef}
      className="glossary-dialog glossary-local-dialog"
      autoFocus
      onClose={requestClose}
    >
      {draft && (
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
          <GlossaryEntryTable
            entries={draft.entries}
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
    <ConfirmDialog
      open={confirmDiscard}
      title={t("settings.glossary.table.discardChanges")}
      message={t("settings.glossary.table.confirmDiscardChanges")}
      confirmLabel={t("settings.glossary.table.discardChanges")}
      onClose={() => setConfirmDiscard(false)}
      onConfirm={onClose}
    />
    </>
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
  return (
    <SettingsDialog
      open={open && Boolean(draft)}
      label={t(draft?.id ? "settings.glossary.editSubscription" : "settings.glossary.addSubscription")}
      saving={saving}
      returnFocusRef={returnFocusRef}
      className="glossary-dialog"
      autoFocus
      onClose={onClose}
    >
      {draft && (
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
            <button className="secondary-button" type="button" disabled={saving} onClick={onClose}>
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

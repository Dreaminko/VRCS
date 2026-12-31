import { useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { BookOpen, Trash2, Upload } from "lucide-react";

import { Popconfirm } from "../../shared/ui/Popconfirm";
import type { DictionarySource } from "../../dictionary/types";
import { PreferenceToggle } from "../SettingsControls";
import { InlineAlert } from "../../shared/ui/InlineAlert";

export function DictionarySettingsSection({
  locale,
  selectionLookupEnabled,
  dictionaries,
  busy,
  message,
  messageError = false,
  progress,
  fileInputRef,
  onSelectionLookupChange,
  onChoose,
  onRemove,
}: {
  locale: string;
  selectionLookupEnabled: boolean;
  dictionaries: DictionarySource[];
  busy: boolean;
  message: string;
  messageError?: boolean;
  progress: number | null;
  fileInputRef: RefObject<HTMLInputElement | null>;
  onSelectionLookupChange: (enabled: boolean) => void;
  onChoose: (file?: File) => Promise<void>;
  onRemove: (dictionary: DictionarySource) => Promise<void>;
}) {
  const { t } = useTranslation();
  const dictionaryBusy = busy;
  const dictionaryMessage = message;
  const dictionaryProgress = progress === null ? null : Math.max(0, Math.min(1, progress));
  const progressPercentage = dictionaryProgress === null ? null : Math.round(dictionaryProgress * 100);
  const dictionaryFileRef = fileInputRef;
  const chooseDictionary = onChoose;
  const removeDictionary = onRemove;
  const [pendingRemoval, setPendingRemoval] = useState<DictionarySource | null>(null);
  const [removing, setRemoving] = useState(false);
  const removalTriggerRef = useRef<HTMLButtonElement>(null);

  const confirmRemoval = async () => {
    if (!pendingRemoval || removing) return;
    setRemoving(true);
    try {
      await removeDictionary(pendingRemoval);
    } finally {
      setRemoving(false);
      setPendingRemoval(null);
    }
  };

  return (
        <section className="learning-settings-group dictionary-section" aria-labelledby="learning-dictionary-title">
          <div className="section-heading">
            <div><BookOpen size={18} /><h3 id="learning-dictionary-title">{t("settings.dictionary.title")}</h3><span>{dictionaries.length ? t("settings.dictionary.importedCount", { count: dictionaries.length }) : t("settings.dictionary.noneImported")}</span></div>
            <button className="secondary-button" type="button" aria-busy={(dictionaryBusy && !removing) || undefined} disabled={dictionaryBusy} onClick={() => dictionaryFileRef.current?.click()}><Upload size={15} />{t("settings.dictionary.importYomitan")}</button>
            <input
              ref={dictionaryFileRef}
              className="dictionary-file-input"
              type="file"
              accept=".zip,application/zip"
              onChange={(event) => void chooseDictionary(event.target.files?.[0])}
            />
          </div>
          <div className="settings-toggle-list settings-feature-toggle">
            <PreferenceToggle
              title={t("settings.dictionary.selectionLookup")}
              checked={selectionLookupEnabled}
              disabled={false}
              onChange={onSelectionLookupChange}
            />
          </div>
          {dictionaries.length ? (
            <div className="dictionary-source-list">
              {dictionaries.map((dictionary) => (
                <div className="dictionary-source-row" key={dictionary.id}>
                  <div className="dictionary-source-icon"><BookOpen size={17} /></div>
                  <div>
                    <strong>{dictionary.title}</strong>
                    <span>{dictionary.source_language.toUpperCase()}{dictionary.target_language ? ` → ${dictionary.target_language.toUpperCase()}` : ""} · {t("settings.dictionary.entryCount", { count: dictionary.entry_count, formatted: new Intl.NumberFormat(locale).format(dictionary.entry_count) })} · {dictionary.revision}</span>
                  </div>
                  <button
                    type="button"
                    aria-busy={(removing && pendingRemoval?.id === dictionary.id) || undefined}
                    disabled={dictionaryBusy}
                    aria-label={t("settings.dictionary.removeNamed", { title: dictionary.title })}
                    data-tooltip={t("settings.dictionary.remove")}
                    onClick={(event) => {
                      removalTriggerRef.current = event.currentTarget;
                      setPendingRemoval(dictionary);
                    }}
                  ><Trash2 size={16} /></button>
                </div>
              ))}
            </div>
          ) : <div className="dictionary-empty">
            <BookOpen size={18} aria-hidden="true" />
            <strong>{t("settings.dictionary.noneImported")}</strong>
            <small>{t("settings.dictionary.emptyHint")}</small>
          </div>}
          <Popconfirm
            open={Boolean(pendingRemoval)}
            anchorRef={removalTriggerRef}
            title={t("settings.dictionary.remove")}
            message={t("settings.dictionary.confirmRemove", { title: pendingRemoval?.title ?? "" })}
            confirmLabel={t("settings.dictionary.remove")}
            busy={removing}
            icon={<Trash2 size={15} />}
            returnFocusRef={removalTriggerRef}
            onClose={() => setPendingRemoval(null)}
            onConfirm={confirmRemoval}
          />
          {dictionaryMessage && (
            messageError ? (
              <InlineAlert tone="error" compact className="dictionary-feedback is-error">
                {dictionaryMessage}
              </InlineAlert>
            ) : (
              <p className="dictionary-feedback" role="status">{dictionaryMessage}</p>
            )
          )}
          {dictionaryBusy && dictionaryProgress !== null && progressPercentage !== null && (
            <div className="dictionary-import-progress">
              <div
                className="dictionary-progress-track"
                role="progressbar"
                aria-label={t("settings.dictionary.progressLabel")}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={progressPercentage}
              >
                <span style={{ width: `${dictionaryProgress * 100}%` }} />
              </div>
              <span aria-hidden="true">{progressPercentage}%</span>
            </div>
          )}
        </section>
  );
}

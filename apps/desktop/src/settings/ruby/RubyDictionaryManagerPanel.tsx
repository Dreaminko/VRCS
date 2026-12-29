import { BookOpenText, Download, RefreshCw, Trash2, X } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useRubyAssets } from "../../ruby/useRubyAssets";
import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { formatBytes } from "../settings-derived";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";

const DICTIONARY_DISPLAY_NAME = "SudachiDict-core";

export function RubyDictionaryRow({
  locale,
  disabled,
  rubyAssets,
}: {
  locale: string;
  disabled: boolean;
  rubyAssets: ReturnType<typeof useRubyAssets>;
}) {
  const { t } = useTranslation();
  const { asset, busy, cancelling, removing, error, download, cancel, remove } = rubyAssets;
  const [confirmDelete, setConfirmDelete] = useState(false);
  const deleteButtonRef = useRef<HTMLButtonElement>(null);

  if (!asset) return null;

  const state = asset.state;
  const progress = asset.total_bytes
    ? Math.min(1, Math.max(0, asset.downloaded_bytes / asset.total_bytes))
    : 0;
  const displayedBytes = state === "ready" && asset.disk_bytes > 0
    ? asset.disk_bytes
    : asset.total_bytes;

  return (
    <>
      <article className={`model-row model-status-${state}`}>
        <div className="model-row-body">
          <div className="model-row-title">
            <strong>{t("settings.ruby.dictionaryName")}</strong>
            {state !== "ready" && (
              <span
                className={`model-status-chip${state === "downloading" ? " is-progress" : state === "error" ? " is-error" : ""}`}
                role="status"
              >
                {t(`settings.recognition.qwenStatus.${state === "missing" ? "not_downloaded" : state}`)}
              </span>
            )}
          </div>
          {state === "downloading" && (
            <div className="model-progress-wrap">
              <div
                className="model-progress-track"
                role="progressbar"
                aria-label={t("settings.recognition.downloadProgress", { name: DICTIONARY_DISPLAY_NAME })}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(progress * 100)}
              >
                <span style={{ width: `${Math.max(0.02, progress) * 100}%` }} />
              </div>
              <span>{Math.round(progress * 100)}%</span>
            </div>
          )}
          {(error || asset.error) && (
            <InlineAlert tone="error" compact className="model-error">
              {error || localizedError(asset.error, t, "settings.ruby.assetFailed")}
              {!error && <ErrorDetailDisclosure detail={asset.error} />}
            </InlineAlert>
          )}
        </div>
        <span className="model-size">{formatBytes(displayedBytes, locale)}</span>
        <div className="model-row-action">
          {state === "ready" ? (
            <button
              ref={deleteButtonRef}
              className="model-delete-button"
              type="button"
              disabled={disabled || busy || removing}
              aria-label={t("settings.recognition.deleteModel", { name: DICTIONARY_DISPLAY_NAME })}
              onClick={() => setConfirmDelete(true)}
            >
              <Trash2 size={16} />
              {t("common.delete")}
            </button>
          ) : state === "downloading" ? (
            <button
              className="secondary-button"
              type="button"
              disabled={disabled || cancelling}
              onClick={() => void cancel()}
            >
              {cancelling ? <RefreshCw size={15} className="spinning" /> : <X size={15} />}
              {t("common.cancel")}
            </button>
          ) : (
            <button
              className="model-download-button"
              type="button"
              disabled={disabled || busy}
              onClick={() => void download()}
            >
              <Download size={16} />
              {t(error || asset.error || state === "error" ? "common.retry" : "common.download")}
            </button>
          )}
        </div>
      </article>
      <Popconfirm
        open={confirmDelete}
        anchorRef={deleteButtonRef}
        title={t("common.delete")}
        message={t("settings.ruby.confirmDelete", { name: DICTIONARY_DISPLAY_NAME })}
        confirmLabel={t("common.delete")}
        busy={removing}
        icon={<Trash2 size={15} />}
        returnFocusRef={deleteButtonRef}
        onClose={() => setConfirmDelete(false)}
        onConfirm={() => {
          void remove().finally(() => setConfirmDelete(false));
        }}
      />
    </>
  );
}

export function RubyDictionaryManagerPanel({
  locale,
  disabled,
  rubyAssets: externalAssets,
}: {
  locale: string;
  disabled: boolean;
  rubyAssets?: ReturnType<typeof useRubyAssets>;
}) {
  const { t } = useTranslation();
  const internalAssets = useRubyAssets(!externalAssets);
  const rubyAssets = externalAssets ?? internalAssets;
  const { asset, loading, error, retry } = rubyAssets;

  return (
    <section className="model-section local-ruby-model" aria-labelledby="local-ruby-heading">
      <div className="section-heading">
        <div>
          <BookOpenText size={18} />
          <h3 id="local-ruby-heading">{t("settings.ruby.localDictionary")}</h3>
        </div>
      </div>
      <LocalPanelStatusGate
        ready={Boolean(asset)}
        loading={loading}
        error={error}
        checkingLabel={t("common.loading")}
        disabled={disabled}
        onRetry={retry}
      >
        {asset ? (
          <div className="model-list">
            <RubyDictionaryRow locale={locale} disabled={disabled} rubyAssets={rubyAssets} />
          </div>
        ) : null}
      </LocalPanelStatusGate>
    </section>
  );
}

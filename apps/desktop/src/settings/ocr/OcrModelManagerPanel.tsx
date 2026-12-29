import { Download, RefreshCw, ScanText, Trash2 } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { formatBytes } from "../settings-derived";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";
import { useOcrModels } from "./useOcrModels";

export function OcrModelManagerPanel({ locale, disabled }: {
  locale: string;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const { models, loading, busy, removing, error, retry, download, remove } = useOcrModels();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const deleteButtonRef = useRef<HTMLButtonElement>(null);
  const state = models?.state ?? "missing";
  const progress = models?.total_bytes
    ? Math.min(1, Math.max(0, models.downloaded_bytes / models.total_bytes))
    : 0;

  return <section className="model-section local-ocr-model" aria-labelledby="local-ocr-heading">
    <div className="section-heading">
      <div>
        <ScanText size={18} />
        <h3 id="local-ocr-heading">{t("settings.vrOcr.localModel")}</h3>
      </div>
    </div>
    <LocalPanelStatusGate
      ready={Boolean(models)}
      loading={loading}
      error={error}
      checkingLabel={t("common.loading")}
      disabled={disabled}
      onRetry={retry}
    >
      {models ? <div className="model-list">
        <article className={`model-row model-status-${state}`}>
          <div className="model-row-body">
            <div className="model-row-title">
              <strong>PP-OCRv6 small</strong>
              <span
                className={
                  state === "ready"
                    ? "model-active-chip"
                    : `model-status-chip${state === "downloading" ? " is-progress" : state === "error" ? " is-error" : ""}`
                }
                role="status"
              >
                {t(`settings.vrOcr.modelStates.${state}`)}
              </span>
            </div>
            {state === "downloading" && <div className="model-progress-wrap">
              <div className="model-progress-track" role="progressbar"
                aria-label={t("settings.recognition.downloadProgress", { name: "PP-OCRv6" })}
                aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress * 100)}>
                <span style={{ width: `${Math.max(0.02, progress) * 100}%` }} />
              </div>
              <span>{Math.round(progress * 100)}%</span>
            </div>}
            {(error || models.error) && (
              <InlineAlert tone="error" compact className="model-error">
                {error || localizedError(models.error, t, "errors.ocr.assetDownloadFailed")}
                {!error && <ErrorDetailDisclosure detail={models.error} />}
              </InlineAlert>
            )}
          </div>
          <span className="model-size">
            {formatBytes(models.total_bytes, locale)}
          </span>
          <div className="model-row-action">
            {state === "ready"
              ? <button ref={deleteButtonRef} className="model-delete-button" type="button"
                disabled={disabled || busy || removing}
                aria-label={t("settings.recognition.deleteModel", { name: "PP-OCRv6 small" })}
                onClick={() => setConfirmDelete(true)}>
                <Trash2 size={16} />{t("common.delete")}
              </button>
              : state === "downloading"
                ? <span className="model-download-state"><RefreshCw size={15} />{t("common.downloading")}</span>
                : <button className="model-download-button" type="button" disabled={disabled || busy}
                  onClick={() => void download()}>
                  <Download size={16} />{t(error || models.error || state === "error" ? "common.retry" : "common.download")}
                </button>}
          </div>
        </article>
      </div> : null}
    </LocalPanelStatusGate>
    <Popconfirm
      open={confirmDelete}
      anchorRef={deleteButtonRef}
      title={t("common.delete")}
      message={t("settings.recognition.confirmDelete", { name: "PP-OCRv6 small" })}
      confirmLabel={t("common.delete")}
      busy={removing}
      icon={<Trash2 size={15} />}
      returnFocusRef={deleteButtonRef}
      onClose={() => setConfirmDelete(false)}
      onConfirm={() => {
        void remove().finally(() => setConfirmDelete(false));
      }} />
  </section>;
}

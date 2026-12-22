import { Box, Download, Square } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { QwenRuntimeStatus } from "../../providers/types";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { formatBytes } from "../settings-derived";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";

export function LlamaRuntimePanel({
  runtime,
  loading,
  error = "",
  onRetry,
  locale,
  disabled,
  onDownload,
  onCancelDownload,
}: {
  runtime: QwenRuntimeStatus | null;
  loading?: boolean;
  error?: string;
  onRetry?: () => Promise<unknown> | void;
  locale: string;
  disabled: boolean;
  onDownload: () => Promise<void>;
  onCancelDownload: () => Promise<void>;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);

  const run = async (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    try {
      await action();
    } finally {
      setBusy(false);
    }
  };

  const installation = runtime?.installation;
  const ready = Boolean(runtime && installation);
  const resolvedLoading = loading ?? (!ready && !error);
  const installing = installation?.status === "downloading" || installation?.status === "verifying";
  const updateAvailable = Boolean(installation?.update_available);

  return (
    <section className="model-section" aria-labelledby="llama-runtime-heading">
      <div className="section-heading">
        <div>
          <Box size={18} />
          <h3 id="llama-runtime-heading">{t("settings.localLlama.runtimeSectionTitle")}</h3>
        </div>
      </div>

      <LocalPanelStatusGate
        ready={ready}
        loading={resolvedLoading}
        error={error}
        checkingLabel={t("settings.localLlama.runtimeChecking")}
        disabled={disabled}
        onRetry={onRetry}
      >
        {installation?.status === "unsupported" ? (
          <div className="model-list">
            <article className="model-row model-status-error">
              <div className="model-row-body">
                <div className="model-row-title">
                  <strong>llama.cpp</strong>
                </div>
                <p role="status">{t("platform.local_llama_unavailable")}</p>
              </div>
            </article>
          </div>
        ) : runtime && installation ? (
          <div className="model-list">
          <article className={`model-row model-status-${runtime.available ? "installed" : installation.status}`}>
            <div className="model-row-body">
              <div className="model-row-title">
                <strong>llama.cpp</strong>
                {runtime.available && (
                  <span className="model-active-chip">
                    {t("settings.recognition.qwenStatus.installed")}
                  </span>
                )}
                {installation.version && (
                  <span className="model-selection-badge">
                    {updateAvailable && installation.installed_version
                      ? `${installation.installed_version} → ${installation.version}`
                      : installation.version}
                  </span>
                )}
                {installation.total_bytes > 0 && (
                  <span className="model-size">{formatBytes(installation.total_bytes, locale)}</span>
                )}
              </div>
              {!runtime.available && (
                <p role="status">
                  {installing
                    ? t(`settings.recognition.qwenStatus.${installation.status}`)
                    : updateAvailable
                      ? t("settings.recognition.qwenRuntimeUpdateAvailable", {
                        current: installation.installed_version ?? "",
                        next: installation.version,
                      })
                      : t("settings.localLlama.runtimeSharedMissing")}
                </p>
              )}
              {installing && (
                <div className="model-progress-wrap">
                  <div
                    className="model-progress-track"
                    role="progressbar"
                    aria-label={t("settings.recognition.downloadProgress", { name: "llama.cpp" })}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(installation.progress * 100)}
                  >
                    <span style={{ width: `${Math.max(0.02, installation.progress) * 100}%` }} />
                  </div>
                  <span>{Math.round(installation.progress * 100)}%</span>
                </div>
              )}
              {installation.error && (
                <InlineAlert tone="error" compact className="model-error">
                  {localizedError(installation.error, t, "errors.localLlama.runtimeDownloadFailed")}
                  <ErrorDetailDisclosure detail={installation.error} />
                </InlineAlert>
              )}
            </div>
            {!runtime.available && (
              <div className="model-row-action">
                {installing ? (
                  <button
                    className="secondary-button"
                    type="button"
                    disabled={disabled || busy}
                    onClick={() => void run(onCancelDownload)}
                  >
                    <Square size={14} />
                    {t("common.cancel")}
                  </button>
                ) : (
                  <button
                    className="model-download-button"
                    type="button"
                    disabled={disabled || busy}
                    onClick={() => void run(onDownload)}
                  >
                    <Download size={16} />
                    {t(
                      installation.status === "error"
                        ? "common.retry"
                        : updateAvailable
                          ? "common.update"
                          : "common.download",
                    )}
                  </button>
                )}
              </div>
            )}
          </article>
        </div>
        ) : null}
      </LocalPanelStatusGate>
      {ready && error && (
        <InlineAlert tone="error" compact className="model-manager-feedback is-error">
          {error}
        </InlineAlert>
      )}
    </section>
  );
}

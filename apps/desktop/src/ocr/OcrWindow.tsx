import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { Check, Copy, LoaderCircle, RefreshCw, TriangleAlert, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { closeDesktopOcr, getDesktopOcrStatus, listenDesktopOcrStatus, scanDesktopOcr } from "./api";
import { applyDesktopOcrStatus, canRescanDesktopOcr, desktopOcrCopyText, desktopOcrProcessing, type DesktopOcrStatus } from "./status";
import { localizedLanguageName } from "../translation/translation-languages";
import { localizedError } from "../shared/app-utils";
import { contentLanguageTag } from "../shared/ui-language";
import { useAppTheme } from "../shared/useAppTheme";
import { RubyText } from "../ruby/RubyText";
import { ensureStandaloneRubyConfigLoaded } from "../ruby/ruby-store";
import "./ocr-window.css";

export function OcrWindow() {
  const { t, i18n } = useTranslation();
  useAppTheme();
  useEffect(() => {
    ensureStandaloneRubyConfigLoaded();
  }, []);
  const title = t("ocrWindow.title");
  useEffect(() => {
    document.title = title;
    if (!isTauri()) return;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) => getCurrentWindow().setTitle(title))
      .catch(() => undefined);
  }, [title]);
  const [status, setStatus] = useState<DesktopOcrStatus | null>(null);
  const [statusError, setStatusError] = useState(false);
  const [reloadCount, setReloadCount] = useState(0);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const [scanning, setScanning] = useState(false);
  const scanningRef = useRef(false);
  const retry = useCallback(() => {
    setStatusError(false);
    setError("");
    setReloadCount((count) => count + 1);
  }, []);
  const close = useCallback(() => {
    void closeDesktopOcr().catch(() => setError(t("ocrWindow.errors.failed")));
  }, [t]);
  useEffect(() => {
    let disposed = false;
    let unlisten: () => void = () => undefined;
    const receive = (next: DesktopOcrStatus, resetCopied: boolean) => {
      if (!disposed) {
        setStatus((current) => applyDesktopOcrStatus(current, next));
        setStatusError(false);
        if (resetCopied) {
          setCopied(false);
          setError("");
        }
      }
    };
    const load = async () => {
      const stop = await listenDesktopOcrStatus((next) => receive(next, true));
      if (disposed) { stop(); return; }
      unlisten = stop;
      const next = await getDesktopOcrStatus();
      receive(next, false);
    };
    void load().catch(() => { if (!disposed) setStatusError(true); });
    return () => { disposed = true; unlisten(); };
  }, [reloadCount]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape") close(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);
  const processing = desktopOcrProcessing(status);
  const canRescan = canRescanDesktopOcr(status, scanning);
  const rescanning = processing || scanning;
  const scan = async () => {
    if (scanningRef.current || !canRescan) return;
    scanningRef.current = true;
    setScanning(true);
    setError("");
    try { await scanDesktopOcr(); }
    catch (reason) { setError(localizedError(reason, t, "ocrWindow.errors.failed")); }
    finally {
      scanningRef.current = false;
      setScanning(false);
    }
  };
  const copy = async () => {
    try { await navigator.clipboard.writeText(desktopOcrCopyText(status?.blocks ?? [])); setCopied(true); }
    catch { setError(t("ocrWindow.copyFailed")); }
  };
  const nativeError = status?.error ?? status?.shortcut_error;
  const nativeErrorMessage = nativeError
    ? t(
        nativeError.startsWith("platform.")
          ? nativeError
          : nativeError.startsWith("capture.")
            ? `errors.${nativeError}`
            : `ocrWindow.errors.${nativeError.replace("desktop_ocr.", "")}`,
        { defaultValue: t("ocrWindow.errors.failed") },
      )
    : "";
  const errorMessage = error || nativeErrorMessage || (statusError ? t("ocrWindow.errors.failed") : "");
  const state = status?.state ?? "idle";
  const stateLabel = status ? t(`ocrWindow.states.${state}`) : t("common.loading");
  return <main className="ocr-window">
    <header className="window-chrome ocr-window-header" data-tauri-drag-region>
      <h1 data-tauri-drag-region>{t("ocrWindow.title")}</h1>
      <div className="window-actions">
        <button className="window-close" type="button" aria-label={t("ocrWindow.close")} data-tooltip={t("ocrWindow.close")} onClick={close}><X size={15} strokeWidth={1.8} /></button>
      </div>
    </header>
    <div className="ocr-window-content" aria-busy={(!status && !statusError) || rescanning}>
      {errorMessage && <div className="error-banner ocr-window-error" role="alert">
        <div className="error-banner-body">
          <span className="error-banner-icon" aria-hidden="true"><TriangleAlert size={15} /></span>
          <span className="error-banner-message">{errorMessage}</span>
        </div>
        {statusError && <div className="error-banner-actions">
          <button className="error-banner-action" type="button" onClick={retry}>{t("common.retry")}</button>
        </div>}
      </div>}
      {status?.timed_out && <p className="ocr-window-notice" role="status"><TriangleAlert size={15} aria-hidden="true" />{t("ocrWindow.timedOut")}</p>}
      {!status?.blocks.length && !errorMessage && !status?.timed_out && <div className="empty-state ocr-window-empty">
        <p role="status" aria-live="polite">
          {(!status || processing) && <LoaderCircle className="spinning" size={16} aria-hidden="true" />}
          <span>{state === "disabled" ? t("ocrWindow.errors.disabled") : stateLabel}</span>
        </p>
      </div>}
      {Boolean(status?.blocks.length) && <div className="ocr-result-list">{status?.blocks.map((block) => <article className="ocr-result-block" key={block.source.id}>
        <p className="ocr-result-source" aria-label={t("ocrWindow.source")}><RubyText text={block.source.text} /></p>
        {block.translations.map((translation, index) => {
          const pending = translation.text === null && processing && translation.error_code !== "translation.not_configured";
          const failed = translation.text === null && !pending;
          return <div className="ocr-result-target" key={`${translation.target_language}-${index}`}>
            {block.translations.length > 1 && <small>{localizedLanguageName(translation.target_language, i18n.resolvedLanguage ?? "en-US")}</small>}
            <p className={`ocr-result-translation${pending ? " ocr-result-placeholder" : failed ? " ocr-result-error" : ""}`}
              role={failed ? "alert" : undefined}
              lang={contentLanguageTag(translation.target_language)}>
              {translation.text ? <RubyText text={translation.text} language={translation.target_language} /> : t(pending ? "ocrWindow.translationPending" : "ocrWindow.translationFailed")}
            </p>
          </div>;
        })}
      </article>)}</div>}
    </div>
    <footer className="ocr-window-toolbar">
      <span className="ocr-window-status" role="status" aria-live="polite">
        {copied ? t("ocrWindow.copied") : ""}
      </span>
      <div className="ocr-window-actions">
        <button className="dock-button" type="button" disabled={!status?.blocks.length}
          aria-label={t(copied ? "ocrWindow.copied" : "ocrWindow.copy")} data-tooltip={t(copied ? "ocrWindow.copied" : "ocrWindow.copy")}
          onClick={() => void copy()}>
          {copied ? <Check /> : <Copy />}
        </button>
        <button className="dock-button active" type="button" disabled={!canRescan}
          aria-label={t("ocrWindow.rescan")} data-tooltip={t("ocrWindow.rescan")} onClick={() => void scan()}>
          <RefreshCw className={rescanning ? "spinning" : undefined} aria-hidden="true" />
        </button>
      </div>
    </footer>
  </main>;
}

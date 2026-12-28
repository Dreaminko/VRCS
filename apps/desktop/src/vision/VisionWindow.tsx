import { useCallback, useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { Check, Copy, Image, LoaderCircle, Mic, RefreshCw, ScanEye, Send, Square, TriangleAlert, X } from "lucide-react";
import { Trans, useTranslation } from "react-i18next";
import {
  askDesktopVision, cancelDesktopVision, captureDesktopVision, closeDesktopVision,
  finishDesktopVisionRecording, getDesktopVisionImage, startDesktopVisionRecording,
} from "./api";
import { canAskDesktopVision, DESKTOP_VISION_QUESTION_LIMIT, desktopVisionBusy, desktopVisionEmptyState, desktopVisionSendKey } from "./status";
import { useDesktopVisionSession } from "./useDesktopVisionSession";
import { localizedError } from "../shared/app-utils";
import { isImeComposingEvent } from "../shared/lib/ime";
import { useAppTheme } from "../shared/useAppTheme";
import { useDocumentHidden } from "../shared/hooks/use-document-hidden";
import { useSmoothStreamText } from "../shared/hooks/use-smooth-stream-text";
import { VisionAnswerMarkdown } from "./VisionAnswerMarkdown";

import "../styles/settings/api-cloud-fields.css";
import "./vision-window.css";

export function VisionWindow() {
  const { t } = useTranslation();
  useAppTheme();
  const title = t("visionWindow.title");
  useEffect(() => {
    document.title = title;
    if (!isTauri()) return;
    void import("@tauri-apps/api/window")
      .then(({ getCurrentWindow }) => getCurrentWindow().setTitle(title))
      .catch(() => undefined);
  }, [title]);
  const { status, draft, setDraft, statusError, retry } = useDesktopVisionSession();
  const [commandError, setCommandError] = useState("");
  const [copyError, setCopyError] = useState(false);
  const [pending, setPending] = useState(false);
  const pendingRef = useRef(false);
  const commandRevision = useRef(0);
  const [copied, setCopied] = useState(false);
  const [preview, setPreview] = useState<{ imageId: number; url: string } | null>(null);
  const [previewError, setPreviewError] = useState<number | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const composing = useRef(false);
  const hidden = useDocumentHidden();
  const imageId = status?.image_id ?? null;
  const busy = desktopVisionBusy(status);
  const isStreamingAnswer = status?.state === "streaming" || status?.state === "requesting";
  const smoothAnswer = useSmoothStreamText(status?.answer ?? "", isStreamingAnswer);
  const emptyState = desktopVisionEmptyState(status);
  const enabled = emptyState === "ready";
  const editable = enabled && imageId !== null && !busy && !pending;
  const sendable = canAskDesktopVision(status, draft) && !pending;
  const questionLength = Array.from(draft.trim()).length;
  const questionTooLong = questionLength > DESKTOP_VISION_QUESTION_LIMIT;

  useEffect(() => {
    let disposed = false;
    let url: string | null = null;
    setPreview(null);
    setPreviewError(null);
    if (imageId !== null && !hidden) {
      void getDesktopVisionImage(imageId).then((bytes) => {
        if (disposed) return;
        url = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "image/png" }));
        setPreview({ imageId, url });
      }).catch(() => { if (!disposed) setPreviewError(imageId); });
    }
    return () => {
      disposed = true;
      if (url) URL.revokeObjectURL(url);
    };
  }, [imageId, hidden]);

  useEffect(() => {
    setCopied(false);
    setCopyError(false);
  }, [status?.answer, imageId]);

  useEffect(() => {
    if (editable && status?.state === "editing") input.current?.focus();
  }, [imageId, status?.state, editable]);

  useEffect(() => {
    if (status?.revision !== undefined) setCommandError("");
  }, [status?.revision]);

  const run = useCallback(async (action: (isCurrent: () => boolean) => Promise<void>, supersede = false) => {
    if (pendingRef.current && !supersede) return;
    const revision = ++commandRevision.current;
    pendingRef.current = true;
    setPending(true);
    setCommandError("");
    setCopyError(false);
    try { await action(() => revision === commandRevision.current); }
    catch (error) {
      if (revision === commandRevision.current) setCommandError(localizedError(error, t, "visionWindow.errors.failed"));
    } finally {
      if (revision === commandRevision.current) { pendingRef.current = false; setPending(false); }
    }
  }, [t]);
  const close = useCallback(() => {
    // Closing must cancel native work even while another command is settling.
    void run(closeDesktopVision, true);
  }, [run]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !isImeComposingEvent(event) && !composing.current) {
        event.preventDefault();
        close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);

  const send = () => {
    if (!sendable || imageId === null) return;
    void run(() => askDesktopVision(draft.trim(), imageId));
  };
  const reselect = () => void run(async (isCurrent) => {
    await cancelDesktopVision();
    if (isCurrent()) await captureDesktopVision();
  }, true);
  const copy = async () => {
    if (!status?.answer) return;
    setCopyError(false);
    try { await navigator.clipboard.writeText(status.answer); setCopied(true); }
    catch { setCopyError(true); }
  };
  const nativeError = status?.error ? localizedError(status.error, t, "visionWindow.errors.failed") : "";
  const errorMessage = copyError
    ? t("visionWindow.copyFailed")
    : commandError || nativeError || (statusError ? t("visionWindow.errors.statusFailed") : "");
  const shortcutError = status?.shortcut_error;

  return <main className="vision-window">
    <header className="window-chrome vision-window-header" data-tauri-drag-region>
      <h1 data-tauri-drag-region><ScanEye size={15} aria-hidden="true" />{t("visionWindow.title")}</h1>
      <div className="window-actions">
        <button className="window-close" type="button" aria-label={t("visionWindow.close")} data-tooltip={t("visionWindow.close")} onClick={close}><X size={15} strokeWidth={1.8} /></button>
      </div>
    </header>
    <div className="vision-window-content" aria-busy={!status || busy || pending}>

      {errorMessage && <div className="error-banner vision-window-error" role="alert">
        <div className="error-banner-body">
          <span className="error-banner-icon" aria-hidden="true"><TriangleAlert size={15} /></span>
          <span className="error-banner-message">{errorMessage}</span>
        </div>
        {statusError && <div className="error-banner-actions">
          <button className="error-banner-action" type="button" onClick={retry}>{t("common.retry")}</button>
        </div>}
      </div>}
      {shortcutError && shortcutError !== status?.error && <p className="vision-window-notice" role="alert">
        <TriangleAlert size={15} aria-hidden="true" />
        {t(shortcutError.startsWith("capture.") ? `errors.${shortcutError}` : `visionWindow.errors.${shortcutError.replace("desktop_vision.", "")}`, { defaultValue: t("visionWindow.errors.shortcutFailed") })}
      </p>}
      {imageId === null && !statusError && !commandError && !nativeError && (emptyState === "loading"
        ? <div className="empty-state vision-window-empty" role="status" aria-live="polite">
            <span className="vision-window-empty-icon" aria-hidden="true"><LoaderCircle className="spinning" size={28} strokeWidth={1.75} /></span>
            <p>{t("common.loading")}</p>
          </div>
        : <div className="empty-state vision-window-empty">
            <span className="vision-window-empty-icon" aria-hidden="true"><ScanEye size={32} strokeWidth={1.5} /></span>
            <h2>{t("visionWindow.title")}</h2>
            <p>{emptyState === "ready"
              ? <Trans i18nKey="visionWindow.captureHint" values={{ shortcut: status?.shortcut || "Ctrl+Alt+V" }} components={{ shortcut: <kbd /> }} />
              : t("visionWindow.errors.disabled")}</p>
          </div>)}
      {imageId !== null && <>
        <figure className="settings-surface vision-window-image-card">
          <figcaption className="vision-window-section-heading"><Image size={15} aria-hidden="true" />{t("visionWindow.preview")}</figcaption>
          <div className="vision-window-preview">
            {previewError === imageId
              ? <p role="alert"><TriangleAlert size={18} aria-hidden="true" />{t("visionWindow.errors.previewFailed")}</p>
              : preview?.imageId === imageId
                ? <img src={preview.url} alt={t("visionWindow.preview")} onError={() => setPreviewError(imageId)} />
                : <p role="status"><LoaderCircle className="spinning" size={18} aria-hidden="true" />{t("visionWindow.loadingPreview")}</p>}
          </div>
        </figure>
        <div className="settings-surface vision-window-question-card">
          <label className="field cloud-text-field vision-window-question" htmlFor="vision-question">
            <span className="vision-window-question-heading">
              <span>{t("visionWindow.question")}</span>
              <span className="vision-window-question-count" aria-hidden="true">{questionLength} / {DESKTOP_VISION_QUESTION_LIMIT}</span>
            </span>
            <textarea id="vision-question" ref={input} value={draft} rows={3} disabled={!editable}
              aria-label={t("visionWindow.question")}
              aria-invalid={questionTooLong || undefined}
              aria-describedby={questionTooLong ? "vision-question-limit" : undefined}
              onChange={(event) => setDraft(event.target.value)}
              onCompositionStart={() => { composing.current = true; }} onCompositionEnd={() => { composing.current = false; }}
              onKeyDown={(event) => {
                if (!composing.current && desktopVisionSendKey(event.nativeEvent)) {
                  event.preventDefault();
                  send();
                }
              }} />

            {questionTooLong && <small id="vision-question-limit" role="status">{t("visionWindow.questionTooLong", { limit: DESKTOP_VISION_QUESTION_LIMIT })}</small>}
          </label>
          {status?.state === "recording" && <p className="vision-window-recording-draft" role="status"><Mic size={14} aria-hidden="true" />{t("visionWindow.recordingDraft", { question: status.question })}</p>}
        </div>

      </>}
      {status?.answer && <section className="vision-window-answer" aria-label={t("visionWindow.answer")}>
        <div className="bubble vision-window-answer-text">
          <VisionAnswerMarkdown streaming={isStreamingAnswer}>
            {isStreamingAnswer ? (smoothAnswer || status.answer) : status.answer}
          </VisionAnswerMarkdown>
        </div>
        <div className="vision-window-answer-actions">
          <button className="secondary-button vision-window-ask-again" type="button" disabled={!editable} onClick={() => { input.current?.focus(); input.current?.select(); }}>{t("visionWindow.askAgain")}</button>
          <button className="secondary-button vision-window-copy" type="button" aria-label={t(copied ? "visionWindow.copied" : "visionWindow.copy")} onClick={() => void copy()}>
            {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
            {t(copied ? "visionWindow.copied" : "visionWindow.copy")}
          </button>
        </div>
      </section>}

    </div>
    <footer className="vision-window-toolbar">
      <span className="vision-window-copy-feedback" role="status" aria-live="polite">{copied ? t("visionWindow.copied") : ""}</span>
      <div className="vision-window-actions" role="group" aria-label={t("visionWindow.title")}>
        <button className="dock-button" type="button" disabled={!enabled} aria-label={t(imageId === null ? "visionWindow.capture" : "visionWindow.reselect")} data-tooltip={t(imageId === null ? "visionWindow.capture" : "visionWindow.reselect")} onClick={reselect}>
          {imageId === null ? <ScanEye aria-hidden="true" /> : <RefreshCw aria-hidden="true" />}

        </button>
        <button className="dock-button" type="button" disabled={!busy && !pending} aria-label={t("visionWindow.cancel")} data-tooltip={t("visionWindow.cancel")} onClick={() => void run(cancelDesktopVision, true)}><X /></button>
        <span className="dock-divider" aria-hidden="true" />
        <button className={`dock-button${status?.state === "recording" ? " active" : ""}`} type="button"
          aria-pressed={status?.state === "recording"}
          disabled={pending || (!editable && status?.state !== "recording")} aria-label={t(status?.state === "recording" ? "visionWindow.finishRecording" : "visionWindow.startRecording")}
          data-tooltip={t(status?.state === "recording" ? "visionWindow.finishRecording" : "visionWindow.startRecording")}
          onClick={() => void run(status?.state === "recording" ? finishDesktopVisionRecording : startDesktopVisionRecording)}>{status?.state === "recording" ? <Square /> : <Mic />}</button>
        <button className="dock-button primary" type="button" disabled={!sendable} aria-label={t("visionWindow.send")} data-tooltip={t("visionWindow.send")} onClick={send}>
          {status?.state === "requesting" || status?.state === "streaming" ? <LoaderCircle className="spinning" aria-hidden="true" /> : <Send aria-hidden="true" />}
        </button>
      </div>
    </footer>
  </main>;
}

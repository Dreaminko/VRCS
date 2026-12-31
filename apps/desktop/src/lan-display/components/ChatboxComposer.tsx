import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, RefObject } from "react";
import { useTranslation } from "react-i18next";
import { ChevronUp, Languages, Loader2, Send } from "lucide-react";

import { DropdownField } from "../../shared/ui/DropdownField.tsx";
import type { DropdownOption } from "../../shared/ui/DropdownField.tsx";
import { isImeComposingEvent } from "../../shared/lib/ime.ts";
import {
  computeComposerSendState,
  isChatTranslationStale,
  langLabel,
  langSearchText,
  preferredMicTarget,
} from "../helpers.ts";
import { FOLLOW_TRANSLATION_VALUE } from "../types.ts";
import type {
  ChatboxStateSnapshot,
  ChatDraftState,
  ChatOutputTarget,
  ChatSendMode,
  TranslationStateSnapshot,
} from "../types.ts";

export interface ChatboxComposerProps {
  visible: boolean;
  detailsOpen: boolean;
  landscapeMode: boolean;
  shellRef: RefObject<HTMLDivElement | null>;
  inputRef: RefObject<HTMLTextAreaElement | null>;
  chatDraft: ChatDraftState;
  chatboxState: ChatboxStateSnapshot | null;
  translationState: TranslationStateSnapshot | null;
  clearingUnitext?: boolean;
  onToggleDetails: () => void;
  onCloseDetails: () => void;
  onOriginalChange: (value: string) => void;
  onTranslationChange: (value: string) => void;
  onTargetChange: (value: string) => void;
  onSendModeChange: (mode: ChatSendMode) => void;
  onOutputTargetChange: (target: ChatOutputTarget) => void;
  onTranslate: () => void;
  onSubmit: () => void;
  onLoadRecent: (index: number) => void;
  onClearUnitext: () => void;
  onHeightChange: () => void;
}

export function ChatboxComposer({
  visible,
  detailsOpen,
  landscapeMode,
  shellRef,
  inputRef,
  chatDraft,
  chatboxState,
  translationState,
  clearingUnitext = false,
  onToggleDetails,
  onCloseDetails,
  onOriginalChange,
  onTranslationChange,
  onTargetChange,
  onSendModeChange,
  onOutputTargetChange,
  onTranslate,
  onSubmit,
  onLoadRecent,
  onClearUnitext,
  onHeightChange,
}: ChatboxComposerProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en-US";
  const dropdownOpenRef = useRef(false);

  const sendState = useMemo(
    () => computeComposerSendState(chatboxState, translationState, chatDraft),
    [chatboxState, translationState, chatDraft],
  );
  const stale = useMemo(
    () => isChatTranslationStale(translationState, chatDraft),
    [translationState, chatDraft],
  );

  // Auto-resize composer textarea
  useLayoutEffect(() => {
    const ta = inputRef.current;
    if (!ta) return;
    ta.style.height = "40px";
    const next = Math.min(94, Math.max(40, ta.scrollHeight));
    ta.style.height = `${next}px`;
    onHeightChange();
  }, [chatDraft.original, visible, inputRef, onHeightChange]);

  // Close popover when clicking outside shell (ignoring floating dropdown menus)
  useEffect(() => {
    if (!detailsOpen) return;
    const onDocClick = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (!target) return;
      if (target.closest(".dropdown-menu")) return;
      if (shellRef.current && !shellRef.current.contains(target)) {
        onCloseDetails();
      }
    };
    document.addEventListener("click", onDocClick);
    return () => document.removeEventListener("click", onDocClick);
  }, [detailsOpen, shellRef, onCloseDetails]);

  const prefTarget = preferredMicTarget(translationState, chatDraft);
  const allLangs =
    translationState?.supported_translation_languages || ["ja", "en", "zh-Hans", "ko"];
  const selectVal = chatDraft.followTranslationSettings
    ? FOLLOW_TRANSLATION_VALUE
    : chatDraft.customTargetLanguage || prefTarget;

  const chatLangOptions: DropdownOption[] = useMemo(
    () => [
      {
        value: FOLLOW_TRANSLATION_VALUE,
        label: `${t("lanDisplay.followTransSettings")} · ${langLabel(prefTarget, locale)}`,
        searchText: `${t("lanDisplay.followTransSettings")} ${langSearchText(prefTarget, locale)}`,
      },
      ...allLangs.map((code) => ({
        value: code,
        label: langLabel(code, locale),
        searchText: langSearchText(code, locale),
      })),
    ],
    [allLangs, locale, prefTarget, t],
  );

  const controlsDisabled = chatDraft.busyStage !== null;
  const inputChars = [...chatDraft.original].length;

  let counterText = "";
  let counterClass = "chatbox-counter";
  let hasCounter = false;
  if (sendState.preview && !sendState.translationPending) {
    counterText = sendState.preview.limit
      ? `${sendState.preview.char_count}/${sendState.preview.limit}`
      : String(sendState.preview.char_count);
    counterClass = `chatbox-counter${!sendState.preview.sendable ? " blocked" : sendState.preview.over_limit ? " over" : ""}`;
    hasCounter = true;
  } else if (inputChars > 0) {
    counterText = String(inputChars);
    counterClass = `chatbox-counter${inputChars > 144 && chatDraft.sendMode === "original" ? " over" : ""}`;
    hasCounter = true;
  }

  let statusText = "";
  let statusError = false;
  if (chatDraft.error) {
    statusText = chatDraft.error;
    statusError = true;
  } else if (!sendState.outputEnabled) {
    statusText = t("lanDisplay.outputDisabledNotice");
    statusError = true;
  } else if (sendState.previewBlocked && sendState.previewLimit) {
    statusText = t("lanDisplay.overLimitHint", { limit: sendState.previewLimit });
    statusError = true;
  }

  const expandLabel = detailsOpen
    ? t("lanDisplay.collapseComposer")
    : t("lanDisplay.expandComposer");

  const handleInputKeyDown = (ev: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (isImeComposingEvent(ev.nativeEvent)) return;
    if (ev.key === "Escape" && detailsOpen && !dropdownOpenRef.current) {
      ev.preventDefault();
      onCloseDetails();
      return;
    }
    if (ev.key === "Enter" && !ev.shiftKey) {
      ev.preventDefault();
      onSubmit();
    }
  };

  // Build send preview block
  const p = sendState.preview;
  const chunks =
    !sendState.translationPending && p && Array.isArray(p.chunks) && p.chunks.length > 1
      ? p.chunks
      : null;
  const truncated = Boolean(!sendState.translationPending && p && p.truncated);
  let previewBadge = "";
  if (!chatDraft.original.trim()) {
    previewBadge = "—";
  } else if (sendState.translationPending) {
    previewBadge = p && p.limit ? `— / ${p.limit}` : "—";
  } else if (p) {
    if (chunks) previewBadge = t("lanDisplay.splitBadge", { count: chunks.length });
    else if (truncated && p.limit) {
      previewBadge = `${t("lanDisplay.truncatedBadge")} · ${p.char_count} / ${p.limit}`;
    } else if (p.limit) previewBadge = `${p.char_count} / ${p.limit}`;
    else previewBadge = String(p.char_count);
  }

  return (
    <footer className="composer-dock" id="composer-dock" hidden={!visible}>
      <div className="composer-shell" id="composer-shell" ref={shellRef}>
        <div
          className="composer-details-popover"
          id="composer-details"
          hidden={!detailsOpen}
        >
          {detailsOpen && (
            <>
              <div className="composer-details-header">
                <strong>{t("lanDisplay.composerOptionsTitle")}</strong>
                <div className="composer-details-controls">
                  {sendState.bothOutputs && (
                    <div className="segmented compact">
                      <button
                        type="button"
                        className={chatDraft.outputTarget === "osc" ? "active" : ""}
                        data-action="set-chat-output"
                        data-val="osc"
                        onClick={() => onOutputTargetChange("osc")}
                      >
                        {t("lanDisplay.outOsc")}
                      </button>
                      <button
                        type="button"
                        className={chatDraft.outputTarget === "unitext" ? "active" : ""}
                        data-action="set-chat-output"
                        data-val="unitext"
                        onClick={() => onOutputTargetChange("unitext")}
                      >
                        {t("lanDisplay.outUnitext")}
                      </button>
                      <button
                        type="button"
                        className={chatDraft.outputTarget === "both" ? "active" : ""}
                        data-action="set-chat-output"
                        data-val="both"
                        onClick={() => onOutputTargetChange("both")}
                      >
                        {t("lanDisplay.outBoth")}
                      </button>
                    </div>
                  )}
                  <div className="segmented compact">
                    <button
                      type="button"
                      className={chatDraft.sendMode === "original" ? "active" : ""}
                      data-action="set-chat-mode"
                      data-val="original"
                      onClick={() => onSendModeChange("original")}
                    >
                      {t("lanDisplay.sendModeOrig")}
                    </button>
                    <button
                      type="button"
                      className={chatDraft.sendMode === "translation" ? "active" : ""}
                      data-action="set-chat-mode"
                      data-val="translation"
                      onClick={() => onSendModeChange("translation")}
                    >
                      {t("lanDisplay.sendModeTrans")}
                    </button>
                    <button
                      type="button"
                      className={chatDraft.sendMode === "bilingual" ? "active" : ""}
                      data-action="set-chat-mode"
                      data-val="bilingual"
                      onClick={() => onSendModeChange("bilingual")}
                    >
                      {t("lanDisplay.sendModeBilingual")}
                    </button>
                  </div>
                </div>
              </div>

              {sendState.muted && (
                <div className="alert-banner warning">
                  {t("lanDisplay.muteBlockedNotice")}
                </div>
              )}

              {sendState.usesTranslation && (
                <>
                  <div className="composer-lang-row">
                    <DropdownField
                      label={t("lanDisplay.followTransSettings")}
                      value={selectVal}
                      options={chatLangOptions}
                      disabled={controlsDisabled}
                      floating={!landscapeMode}
                      floatingLayer="page"
                      searchable={chatLangOptions.length > 8}
                      searchPlaceholder={t("lanDisplay.searchPlaceholder")}
                      emptyLabel={t("lanDisplay.searchEmpty")}
                      onOpenChange={(open) => {
                        dropdownOpenRef.current = open;
                      }}
                      onChange={onTargetChange}
                    />
                    <button
                      type="button"
                      className="secondary-btn"
                      disabled={controlsDisabled || !chatDraft.original.trim()}
                      data-action="chat-translate"
                      onClick={onTranslate}
                    >
                      {chatDraft.busyStage === "translate" ? (
                        <Loader2 className="spinning" aria-hidden="true" />
                      ) : (
                        <Languages aria-hidden="true" />
                      )}
                      <span>{t("lanDisplay.previewTransBtn")}</span>
                    </button>
                  </div>

                  <div>
                    <div className="composer-field-label">
                      <span>{t("lanDisplay.transFieldLabel")}</span>
                      <span
                        className="stale-tag"
                        id="composer-stale-tag"
                        hidden={!stale}
                      >
                        {t("lanDisplay.transStaleTag")}
                      </span>
                    </div>
                    <textarea
                      className={`textarea-input${stale ? " stale" : ""}`}
                      id="composer-trans-input"
                      maxLength={5000}
                      placeholder={t("lanDisplay.chatTransPlaceholder")}
                      disabled={controlsDisabled}
                      value={chatDraft.translation}
                      onChange={(e) => onTranslationChange(e.target.value)}
                    />
                  </div>
                </>
              )}

              <div id="composer-preview-host">
                <div
                  className={`chatbox-preview${sendState.previewBlocked ? " over-limit" : ""}${truncated ? " truncated" : ""}`}
                >
                  <div className="chatbox-preview-head">
                    <span>{t("lanDisplay.previewHeading")}</span>
                    <output>{previewBadge}</output>
                  </div>
                  {!chatDraft.original.trim() ? (
                    <p className="chatbox-preview-text placeholder">
                      {t("lanDisplay.previewEmpty")}
                    </p>
                  ) : sendState.translationPending ? (
                    <p className="chatbox-preview-text placeholder">
                      {t("lanDisplay.previewPending")}
                    </p>
                  ) : chunks ? (
                    <ul className="chatbox-preview-chunks">
                      {chunks.map((c, idx) => (
                        <li key={idx}>
                          <span>{c}</span>
                          <small>
                            {[...c].length}
                            {p?.limit ? `/${p.limit}` : ""}
                          </small>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="chatbox-preview-text">
                      {p?.text || chatDraft.original}
                    </p>
                  )}
                </div>
              </div>

              {(sendState.unitextEnabled || chatDraft.recent.length > 0) && (
                <div className="row-between">
                  <div className="recent-chips">
                    {chatDraft.recent.map((item, idx) => (
                      <button
                        key={idx}
                        type="button"
                        className="recent-chip"
                        data-action="load-recent-chat"
                        data-idx={idx}
                        title={item.original}
                        onClick={() => onLoadRecent(idx)}
                      >
                        {item.original}
                      </button>
                    ))}
                  </div>
                  {sendState.unitextEnabled && (
                    <button
                      type="button"
                      className="secondary-btn compact"
                      data-action="clear-unitext"
                      disabled={clearingUnitext}
                      onClick={onClearUnitext}
                    >
                      {clearingUnitext && <Loader2 className="spinning" aria-hidden="true" />}
                      <span>{t("lanDisplay.clearUnitextBtn")}</span>
                    </button>
                  )}
                </div>
              )}
            </>
          )}
        </div>

        <div
          className={`composer-inline-status${statusError ? " error" : ""}`}
          id="composer-inline-status"
        >
          {statusText}
        </div>

        <div
          className={`composer-pill-bar${sendState.previewBlocked ? " over-limit" : ""}`}
          id="composer-pill-bar"
        >
          <button
            type="button"
            className="chatbox-expand-btn"
            id="composer-expand-btn"
            data-action="toggle-composer-details"
            aria-expanded={detailsOpen}
            aria-label={expandLabel}
            title={expandLabel}
            onClick={onToggleDetails}
          >
            <span className="chatbox-expand-chevron">
              <ChevronUp aria-hidden="true" />
            </span>
          </button>

          <div className="chatbox-quick-input" id="composer-input-box">
            <label className="sr-only" htmlFor="composer-input" id="composer-input-label">
              {t("lanDisplay.composerPlaceholder")}
            </label>
            <textarea
              ref={inputRef}
              id="composer-input"
              rows={1}
              maxLength={5000}
              placeholder={t("lanDisplay.composerPlaceholder")}
              aria-busy={controlsDisabled || undefined}
              disabled={controlsDisabled}
              value={chatDraft.original}
              onChange={(e) => onOriginalChange(e.target.value)}
              onKeyDown={handleInputKeyDown}
            />
            <div
              className="chatbox-quick-meta"
              id="composer-quick-meta"
              hidden={!sendState.muted && !hasCounter}
            >
              <span
                className="mute-pill"
                id="composer-mute-pill"
                hidden={!sendState.muted}
                title={t("lanDisplay.muteBlockedNotice")}
              >
                {t("lanDisplay.mutedBadge")}
              </span>
              <output className={counterClass} id="composer-counter">
                {counterText}
              </output>
            </div>
          </div>

          <button
            type="button"
            className="chatbox-send-btn"
            id="composer-send-btn"
            data-action="composer-submit"
            disabled={!sendState.canSend}
            aria-label={t("lanDisplay.sendBtnLabel")}
            title={t("lanDisplay.sendBtnLabel")}
            onClick={onSubmit}
          >
            {chatDraft.busyStage !== null ? (
              <Loader2 className="spinning" aria-hidden="true" />
            ) : (
              <Send aria-hidden="true" />
            )}
          </button>
        </div>
      </div>
    </footer>
  );
}

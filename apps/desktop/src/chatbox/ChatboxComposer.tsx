import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronUp,
  Languages,
  LoaderCircle,
  Send,
} from "lucide-react";

import type {
  ChatboxPreview,
} from "./types";
import {
  type ChatboxDraft,
  updateChatboxTranslation,
} from "./chatbox";
import { useChatboxComposerState } from "./chatbox-store";
import { LanguagePicker } from "../shared/ui/LanguagePicker";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { SegmentedToggleGroup } from "../shared/ui/SegmentedToggleGroup";
import { isImeComposingEvent } from "../shared/lib/ime";
import type { DropdownOption } from "../shared/ui/DropdownField";
import {
  languageSearchText,
  localizedLanguageName,
  translationLanguage,
} from "../translation/translation-languages";
import "../styles/chatbox.css";

const FOLLOW_TRANSLATION_VALUE = "__follow_translation__";

export function ChatboxComposer({
  draft: draftProp,
  preferredTarget: preferredTargetProp,
  preview: previewProp,
  busy: busyProp,
  feedback: feedbackProp,
  translationStale: translationStaleProp,
  oscEnabled,
  unitextEnabled = false,
  languageCodes,
  allowCustomLanguage,
  onDraftChange,
  onTranslate,
  onSend,
  inline = false,
  closing = false,
  expanded: controlledExpanded,
  onExpandedChange,
  onClose,
}: {
  draft?: ChatboxDraft;
  preferredTarget?: string;
  preview?: ChatboxPreview;
  busy?: "translate" | "send" | null;
  feedback?: { tone: "success" | "error"; text: string } | null;
  translationStale?: boolean;
  oscEnabled: boolean;
  unitextEnabled?: boolean;
  languageCodes: readonly string[];
  allowCustomLanguage: boolean;
  onDraftChange: (draft: ChatboxDraft) => void;
  onTranslate: () => Promise<void>;
  onSend: () => Promise<boolean>;
  inline?: boolean;
  closing?: boolean;
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  onClose?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const useStoreState = draftProp === undefined
    || preferredTargetProp === undefined
    || previewProp === undefined
    || busyProp === undefined
    || feedbackProp === undefined
    || translationStaleProp === undefined;
  const storeState = useChatboxComposerState(useStoreState);
  const draft = draftProp ?? storeState.draft;
  const preferredTarget = preferredTargetProp ?? storeState.preferredTarget;
  const preview = previewProp ?? storeState.preview;
  const busy = busyProp !== undefined ? busyProp : storeState.busy;
  const feedback = feedbackProp !== undefined ? feedbackProp : storeState.feedback;
  const translationStale = translationStaleProp ?? storeState.translationStale;
  const originalRef = useRef<HTMLTextAreaElement | null>(null);
  const [localExpanded, setLocalExpanded] = useState(false);
  const expanded = controlledExpanded ?? localExpanded;
  const setExpanded = (next: boolean) => {
    setLocalExpanded(next);
    onExpandedChange?.(next);
  };

  useEffect(() => {
    if (closing) return;
    const frame = requestAnimationFrame(() => originalRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [closing]);

  const update = (partial: Partial<ChatboxDraft>) => {
    onDraftChange({ ...draft, ...partial });
  };
  const controlsDisabled = busy !== null;
  const usesTranslation = draft.send_mode !== "original";
  const effectiveTarget = draft.follow_translation_settings ? preferredTarget : draft.target_language;
  const locale = i18n.resolvedLanguage ?? "en-US";
  const followLanguageOptions = useMemo<DropdownOption[]>(() => {
    const preferredLanguage = translationLanguage(preferredTarget);
    const followLabel = t("chatbox.followTranslationSettings");
    return [{
      value: FOLLOW_TRANSLATION_VALUE,
      label: `${followLabel} · ${localizedLanguageName(preferredTarget, locale)}`,
      description: preferredTarget,
      searchText: `${followLabel} ${preferredLanguage ? languageSearchText(preferredLanguage, locale) : preferredTarget}`,
    }];
  }, [locale, preferredTarget, t]);
  const modeSummary = usesTranslation
    ? `${t(`chatbox.modes.${draft.send_mode}`)} · ${localizedLanguageName(effectiveTarget, locale)}`
    : t("chatbox.modes.original");
  const translationAvailable = Boolean(draft.translation?.trim());
  const translationPending = usesTranslation
    && (!translationAvailable || translationStale);
  const outputEnabled = oscEnabled || unitextEnabled;
  const bothOutputsEnabled = oscEnabled && unitextEnabled;
  const previewLimit = preview.limit;
  const previewBlocked = !translationPending && preview.over_limit && !preview.sendable;
  const previewTruncated = !translationPending && preview.truncated;
  const previewChunks = !translationPending && preview.chunks && preview.chunks.length > 1
    ? preview.chunks
    : null;
  const sendDisabledReason = !outputEnabled
    ? t("chatbox.outputDisabled")
    : previewBlocked && previewLimit !== null
      ? t("chatbox.overLimitHint", { limit: previewLimit })
      : null;
  const canSend = outputEnabled
    && !controlsDisabled
    && Boolean(draft.original.trim())
    && (translationPending || preview.sendable);
  const inputCount = [...draft.original].length;
  const inputOverLimit = previewBlocked;
  const sendLabel = busy === "translate"
    ? t("translation.translating")
    : busy === "send"
      ? t("chatbox.sending")
      : t("chatbox.send");
  const submit = () => {
    if (!canSend) return;
    void onSend().then((sent) => {
      if (sent) originalRef.current?.focus();
    });
  };

  const detailsPanel = (
    <div
      className="motion-reveal chatbox-details-reveal"
      data-open={expanded ? "true" : undefined}
      aria-hidden={!expanded}
      inert={!expanded}
    >
      <div className="motion-reveal-clip chatbox-details-clip">
        <div className="chatbox-details" id="chatbox-details">
          <header className="chatbox-details-header">
            <h2>{t("chatbox.detailsTitle")}</h2>
            <div className="chatbox-details-controls">
              {bothOutputsEnabled && (
                <SegmentedControl
                  label={t("chatbox.outputTarget")}
                  value={draft.output_target}
                  disabled={controlsDisabled}
                  options={[
                    { value: "osc", label: t("chatbox.outputTargets.osc") },
                    { value: "unitext", label: t("chatbox.outputTargets.unitext") },
                    { value: "both", label: t("chatbox.outputTargets.both") },
                  ]}
                  onChange={(output_target) => update({ output_target })}
                />
              )}
              <SegmentedControl
                label={t("chatbox.sendMode")}
                value={draft.send_mode}
                disabled={controlsDisabled}
                options={[
                  { value: "original", label: t("chatbox.modes.original") },
                  { value: "translation", label: t("chatbox.modes.translation") },
                  { value: "bilingual", label: t("chatbox.modes.bilingual") },
                ]}
                onChange={(send_mode) => update({ send_mode })}
              />
            </div>
          </header>

          {usesTranslation && (
            <>
              <div className="chatbox-language-control">
                <LanguagePicker
                  compact
                  floating
                  label={t("chatbox.targetLanguage")}
                  value={draft.follow_translation_settings ? FOLLOW_TRANSLATION_VALUE : draft.target_language}
                  disabled={controlsDisabled}
                  languageCodes={languageCodes}
                  leadingOptions={followLanguageOptions}
                  allowCustom={allowCustomLanguage}
                  onChange={(next) => (next === FOLLOW_TRANSLATION_VALUE
                    ? update({ follow_translation_settings: true })
                    : update({ follow_translation_settings: false, target_language: next }))}
                />
                <button
                  className="chatbox-secondary-button"
                  type="button"
                  disabled={controlsDisabled || !draft.original.trim()}
                  onClick={() => void onTranslate()}
                >
                  {busy === "translate" ? <LoaderCircle className="chatbox-spinner" size={16} /> : <Languages size={16} />}
                  {t(busy === "translate" ? "translation.translating" : "chatbox.translate")}
                </button>
              </div>

              <label className={`chatbox-text-field ${translationStale ? "stale" : ""}`}>
                <span>
                  {t("chatbox.translation")}
                  {translationStale && <small>{t("chatbox.translationStale")}</small>}
                </span>
                <textarea
                  value={draft.translation ?? ""}
                  maxLength={5000}
                  placeholder={t("chatbox.translationPlaceholder")}
                  disabled={controlsDisabled}
                  onChange={(event) => onDraftChange(updateChatboxTranslation(draft, event.target.value))}
                />
              </label>
            </>
          )}

          <div className={`chatbox-preview ${previewBlocked ? "over-limit" : ""} ${previewTruncated ? "truncated" : ""}`}>
            <div className="chatbox-preview-heading">
              <span>{t("chatbox.preview")}</span>
              <output>
                {previewLimit === null
                  ? (translationPending ? "—" : preview.char_count)
                  : translationPending
                    ? `— / ${previewLimit}`
                    : previewChunks
                      ? t("chatbox.splitBadge", { count: previewChunks.length })
                      : previewTruncated
                        ? `${t("chatbox.truncatedBadge")} · ${preview.char_count} / ${previewLimit}`
                        : `${preview.char_count} / ${previewLimit}`}
              </output>
            </div>
            {previewChunks ? (
              <ul className="chatbox-preview-chunks">
                {previewChunks.map((chunk, index) => (
                  <li key={index}>
                    <span>{chunk}</span>
                    <small>{[...chunk].length} / {previewLimit}</small>
                  </li>
                ))}
              </ul>
            ) : (
              <p className={translationPending || !preview.text ? "is-placeholder" : undefined}>{translationPending
                ? t("chatbox.translationPreviewPending")
                : preview.text || t("chatbox.previewEmpty")}</p>
            )}
          </div>
        </div>
      </div>
    </div>
  );

  return (
    <section
      className={`chatbox-composer ${expanded ? "expanded" : "compact"}${inline ? " chatbox-composer-inline" : ""}${closing ? " closing" : ""}`}
      aria-label={t("chatbox.title")}
      aria-hidden={closing || undefined}
      aria-busy={busy === "translate" || busy === "send"}
      inert={closing}
      onKeyDown={(event) => {
        if (isImeComposingEvent(event)) return;
        if (event.key === "Escape" && (expanded || onClose)) {
          event.preventDefault();
          event.stopPropagation();
          if (expanded) {
            setExpanded(false);
            originalRef.current?.focus();
          } else onClose?.();
          return;
        }
        if (event.key === "Enter" && event.ctrlKey && !event.shiftKey && canSend) {
          event.preventDefault();
          submit();
        }
      }}
    >
      {!inline && detailsPanel}

      <div className="chatbox-quick-row">
        <button
          className="chatbox-expand-button"
          type="button"
          aria-expanded={expanded}
          aria-controls="chatbox-details"
          aria-label={t(expanded ? "chatbox.collapseDetails" : "chatbox.expandDetails")}
          data-tooltip={t(expanded ? "chatbox.collapseDetails" : "chatbox.expandDetails")}
          onClick={() => setExpanded(!expanded)}
        >
          <ChevronUp
            size={20}
            className={`chatbox-expand-chevron ${expanded !== inline ? "rotated" : ""}`}
          />
        </button>
        <div className={`chatbox-quick-input ${inputOverLimit ? "over-limit" : ""}`}>
          <label className="sr-only" htmlFor="chatbox-original-input">{t("chatbox.original")}</label>
          <textarea
            id="chatbox-original-input"
            ref={originalRef}
            rows={1}
            value={draft.original}
            maxLength={5000}
            placeholder={t("chatbox.originalPlaceholder")}
            aria-busy={controlsDisabled || undefined}
            disabled={controlsDisabled}
            onChange={(event) => update({ original: event.target.value })}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.shiftKey || isImeComposingEvent(event)) return;
              event.preventDefault();
              event.stopPropagation();
              submit();
            }}
          />
          <div className="chatbox-quick-meta">
            <button
              type="button"
              className="chatbox-mode-badge"
              aria-label={t(expanded ? "chatbox.collapseDetails" : "chatbox.expandDetails")}
              onClick={() => setExpanded(!expanded)}
            >
              {modeSummary}
            </button>
            <output aria-label={t("chatbox.inputCount", { count: inputCount })}>
              {inputOverLimit ? `${inputCount}/${previewLimit}` : inputCount}
            </output>
          </div>
        </div>
        <button
          className="chatbox-send-button"
          type="button"
          aria-busy={controlsDisabled || undefined}
          disabled={!canSend}
          aria-label={sendLabel}
          data-tooltip={!controlsDisabled && sendDisabledReason ? sendDisabledReason : sendLabel}
          onClick={submit}
        >
          {controlsDisabled
            ? <LoaderCircle className="chatbox-spinner" size={20} />
            : <Send size={20} />}
        </button>
      </div>

      {!outputEnabled && (
        <InlineAlert tone="error" compact className="chatbox-inline-message error">
          {t("chatbox.outputDisabled")}
        </InlineAlert>
      )}
      {feedback && (
        feedback.tone === "error" ? (
          <InlineAlert tone="error" compact role="status" className="chatbox-inline-message error">
            {feedback.text}
          </InlineAlert>
        ) : (
          <p className={`chatbox-inline-message ${feedback.tone}`} role="status">{feedback.text}</p>
        )
      )}
      {outputEnabled && !feedback && (!inline || !expanded) && Boolean(draft.original.trim()) && sendDisabledReason && (
        <InlineAlert tone="error" compact role="status" className="chatbox-inline-message error">
          {sendDisabledReason}
        </InlineAlert>
      )}
      {inline && detailsPanel}
    </section>
  );
}

function SegmentedControl<T extends string>({ label, value, disabled = false, options, onChange }: {
  label: string;
  value: T;
  disabled?: boolean;
  options: Array<{ value: T; label: string }>;
  onChange: (value: T) => void;
}) {
  return (
    <SegmentedToggleGroup className="chatbox-segmented" aria-label={label}>
      {options.map((option) => (
        <button
          type="button"
          key={option.value}
          disabled={disabled}
          className={option.value === value ? "active" : ""}
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
        >{option.label}</button>
      ))}
    </SegmentedToggleGroup>
  );
}

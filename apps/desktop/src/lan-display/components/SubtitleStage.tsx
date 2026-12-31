import { useMemo } from "react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Check, Copy, Filter, Globe, Languages, Loader2 } from "lucide-react";

import type { JaRubyScript } from "../../shared/protocol/ruby.ts";
import {
  collectSubtitleTranslations,
  contentLanguageTag,
  formatTime,
  getVisiblePartials,
  isSourceLocallyVisible,
  langLabel,
  speakerDisplayInfo,
  subtitleKey,
} from "../helpers.ts";
import { computeLanSubtitleRubyHint } from "../ruby.ts";
import type { LanRubyEngine } from "../ruby.ts";
import type {
  CaptureStateSnapshot,
  ChatboxStateSnapshot,
  HostConfig,
  LanDisplayPrefs,
  LanSubtitle,
  PartialSubtitleEntry,
  TranslationStateSnapshot,
  VisibleTranslation,
} from "../types.ts";
import { resolveRubyClassName, RubyRuns } from "./RubyText.tsx";
import { SourceIcon } from "./SourceIcon.tsx";

export interface SubtitleStageProps {
  stageRef: RefObject<HTMLElement | null>;
  hidden: boolean;
  subtitles: LanSubtitle[];
  partials: ReadonlyMap<string, PartialSubtitleEntry>;
  translationPartials: ReadonlyMap<number, ReadonlyMap<string, string>>;
  translatingIds: ReadonlySet<number>;
  failedTranslations: ReadonlyMap<number, ReadonlySet<string>>;
  copiedSubId: number | null;
  hasMoreHistory: boolean;
  loadingOlder: boolean;
  hostConfig: HostConfig;
  captureState: CaptureStateSnapshot;
  translationState: TranslationStateSnapshot | null;
  chatboxState: ChatboxStateSnapshot | null;
  prefs: LanDisplayPrefs;
  rubyEngine: LanRubyEngine;
  rubyEnabled: boolean;
  rubyScript: JaRubyScript;
  rubyVersion: number;
  enteringKeys: ReadonlySet<string>;
  onAnimationDone: (key: string) => void;
  onLoadOlder: () => void;
  onResetFilters: () => void;
  onCopySubtitle: (sub: LanSubtitle) => void;
  onTranslateSubtitle: (id: number) => void;
}

function BubbleContent({
  originalText,
  origLang,
  origHint,
  origStreamKey,
  translationsList,
  isTranslating,
  hasFailed,
  origStreaming,
  displayMode,
  rubyEngine,
  rubyEnabled,
  rubyScript,
}: {
  originalText: string;
  origLang: string | null;
  origHint: string | null;
  origStreamKey: string | null;
  translationsList: VisibleTranslation[];
  isTranslating: boolean;
  hasFailed: boolean;
  origStreaming: boolean;
  displayMode: LanDisplayPrefs["displayMode"];
  rubyEngine: LanRubyEngine;
  rubyEnabled: boolean;
  rubyScript: JaRubyScript;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en-US";

  const origRuby = resolveRubyClassName(
    originalText,
    rubyEngine,
    rubyEnabled,
    rubyScript,
    origLang,
    origHint,
    origStreaming ? origStreamKey : null,
  );
  const origRubyCls = origRuby.hasRuby ? "vrcs-has-ruby" : origRuby.reserved ? "vrcs-ruby-reserved" : "";
  const origLangTag = contentLanguageTag(origLang || origHint) || undefined;

  const showLangTag = translationsList.length > 1;
  const hasTranslations = translationsList.length > 0;

  const renderedTranslations = hasTranslations ? (
    <>
      {translationsList.map((tr) => {
        const streamKey = tr.streaming && origStreamKey ? `tr:${origStreamKey}:${tr.target_language}` : null;
        const r = resolveRubyClassName(tr.text, rubyEngine, rubyEnabled, rubyScript, tr.target_language, null, streamKey);
        const cls = r.hasRuby ? "vrcs-has-ruby" : r.reserved ? "vrcs-ruby-reserved" : "";
        const langAttr = contentLanguageTag(tr.target_language) || undefined;
        return (
          <div key={tr.target_language} className={`trans-item ${cls}`.trim()} lang={langAttr}>
            {tr.groupCount > 1 && (
              <small className="source-group-badge">
                {t("lanDisplay.sharedTranslation", { count: tr.groupCount })}
              </small>
            )}
            {showLangTag && (
              <span className="trans-lang-tag">{langLabel(tr.target_language, locale)}</span>
            )}
            <RubyRuns text={tr.text} runs={r.runs} streaming={tr.streaming} />
          </div>
        );
      })}
    </>
  ) : null;

  const statusNode = !hasTranslations && isTranslating ? (
    <div className="caption-pending">
      <span>{t("lanDisplay.translating")}</span>
      <span className="streaming-ellipsis" aria-hidden="true">…</span>
    </div>
  ) : !hasTranslations && hasFailed ? (
    <div className="caption-error">{t("lanDisplay.transFailed")}</div>
  ) : null;

  if (displayMode === "translation_only") {
    if (renderedTranslations) {
      return <div className="caption-primary">{renderedTranslations}</div>;
    }
    return (
      <>
        <p className={`caption-secondary ${origRubyCls}`.trim()} lang={origLangTag}>
          <RubyRuns text={originalText} runs={origRuby.runs} streaming={origStreaming} />
        </p>
        {statusNode}
      </>
    );
  }

  if (displayMode === "original_first") {
    return (
      <>
        <p className={`caption-primary ${origRubyCls}`.trim()} lang={origLangTag}>
          <RubyRuns text={originalText} runs={origRuby.runs} streaming={origStreaming} />
        </p>
        {(renderedTranslations || statusNode) && (
          <>
            <div className="bubble-divider" aria-hidden="true" />
            <div className="caption-secondary">{renderedTranslations || statusNode}</div>
          </>
        )}
      </>
    );
  }

  // translation_first (default)
  if (renderedTranslations) {
    return (
      <>
        <div className="caption-primary">{renderedTranslations}</div>
        <div className="bubble-divider" aria-hidden="true" />
        <p className={`caption-secondary ${origRubyCls}`.trim()} lang={origLangTag}>
          <RubyRuns text={originalText} runs={origRuby.runs} streaming={origStreaming} />
        </p>
      </>
    );
  }

  return (
    <>
      <p className={`caption-primary ${origRubyCls}`.trim()} lang={origLangTag}>
        <RubyRuns text={originalText} runs={origRuby.runs} streaming={origStreaming} />
      </p>
      {statusNode && (
        <>
          <div className="bubble-divider" aria-hidden="true" />
          {statusNode}
        </>
      )}
    </>
  );
}

export function SubtitleStage({
  stageRef,
  hidden,
  subtitles,
  partials,
  translationPartials,
  translatingIds,
  failedTranslations,
  copiedSubId,
  hasMoreHistory,
  loadingOlder,
  hostConfig,
  captureState,
  translationState,
  chatboxState,
  prefs,
  rubyEngine,
  rubyEnabled,
  rubyScript,
  rubyVersion,
  enteringKeys,
  onAnimationDone,
  onLoadOlder,
  onResetFilters,
  onCopySubtitle,
  onTranslateSubtitle,
}: SubtitleStageProps) {
  const { t } = useTranslation();

  const visibleSubs = useMemo(
    () => subtitles.filter((s) => isSourceLocallyVisible(s.source || "speaker", hostConfig, prefs)),
    [subtitles, hostConfig, prefs],
  );

  const visiblePartials = useMemo(
    () => getVisiblePartials(partials, subtitles, hostConfig, prefs),
    [partials, subtitles, hostConfig, prefs],
  );

  const canControlTrans = Boolean(hostConfig.effective_permissions.allow_translation_control);
  const isManualMode = translationState?.translation_mode === "manual";
  const hasVisibleContent = visibleSubs.length > 0 || visiblePartials.length > 0;

  // Reference rubyVersion so React re-renders ruby spans when async annotations arrive
  void rubyVersion;

  return (
    <main className="stage" id="stage" ref={stageRef} hidden={hidden}>
      <div className="stage-inner">
        <div className="stage-older" id="stage-older">
          {hasMoreHistory && subtitles.length > 0 && (
            <button
              type="button"
              className="older-btn"
              aria-busy={loadingOlder || undefined}
              disabled={loadingOlder}
              data-action="load-older"
              onClick={onLoadOlder}
            >
              {loadingOlder && <Loader2 className="spinning" aria-hidden="true" />}
              <span>
                {loadingOlder ? t("lanDisplay.loadingOlder") : t("lanDisplay.loadOlder")}
              </span>
            </button>
          )}
        </div>

        <div className="stage-empty" id="stage-empty">
          {!hasVisibleContent &&
            (subtitles.length > 0 ? (
              <div className="empty-stage">
                <Filter aria-hidden="true" />
                <strong>{t("lanDisplay.emptyFilteredTitle")}</strong>
                <button
                  type="button"
                  className="secondary-btn compact"
                  data-action="reset-filters"
                  onClick={onResetFilters}
                >
                  {t("lanDisplay.clearFiltersBtn")}
                </button>
              </div>
            ) : (
              <div className="empty-stage">
                <Languages aria-hidden="true" />
                <strong>{t("lanDisplay.emptyTitle")}</strong>
                <p>
                  {captureState.capture_running
                    ? t("lanDisplay.emptyHintCapturing")
                    : t("lanDisplay.emptyHintStandby")}
                </p>
              </div>
            ))}
        </div>

        <div className="stage-list" id="stage-list">
          {visibleSubs.map((sub, idx) => {
            const key = subtitleKey(sub, idx);
            const src = sub.source || "speaker";

            if (src === "world") {
              const labelText = t("lanDisplay.enteredWorld", { name: sub.text });
              return (
                <div key={key} className="world-marker" data-sub-key={key}>
                  <span className="world-marker-line" aria-hidden="true" />
                  <span className="world-marker-label">
                    <Globe aria-hidden="true" />
                    <span>{labelText}</span>
                  </span>
                  <span className="world-marker-line" aria-hidden="true" />
                </div>
              );
            }

            const isSelf = src === "microphone" || src === "chatbox";
            const filteredTrans = collectSubtitleTranslations(
              sub,
              true,
              hostConfig,
              prefs,
              translationPartials,
            );
            const isTranslating = sub.id != null && translatingIds.has(sub.id);
            const failedSet = sub.id != null ? failedTranslations.get(sub.id) : undefined;
            const hasFailed = Boolean(failedSet && failedSet.size > 0);
            const hasAnyCompleted = Array.isArray(sub.translations) && sub.translations.length > 0;
            const showManualAction =
              canControlTrans &&
              sub.id != null &&
              !isTranslating &&
              (hasFailed || (isManualMode && !hasAnyCompleted));
            const actionLabel = hasFailed ? t("lanDisplay.retryBtn") : t("lanDisplay.translateBtn");
            const isCopied = sub.id != null && copiedSubId === sub.id;
            const info = speakerDisplayInfo(sub, chatboxState, t);
            const timeStr = formatTime(sub.created_at);
            const origLang = sub.language || sub.detected_language || null;
            const origHint = computeLanSubtitleRubyHint(src, sub.translations, translationState);
            const streamKey = sub.id != null ? `sub:${sub.id}` : null;
            const isEntering = enteringKeys.has(key);

            const copyBtn =
              sub.id != null ? (
                <button
                  type="button"
                  className={`meta-copy-btn${isCopied ? " copied" : ""}`}
                  data-action="copy-sub"
                  data-id={sub.id}
                  aria-label={t("lanDisplay.copyBtnLabel")}
                  title={t("lanDisplay.copyBtnLabel")}
                  onClick={() => onCopySubtitle(sub)}
                >
                  {isCopied ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />}
                </button>
              ) : null;

            const transBtn =
              showManualAction && sub.id != null ? (
                <button
                  type="button"
                  className="meta-action-btn"
                  data-action="translate-sub"
                  data-id={sub.id}
                  onClick={() => onTranslateSubtitle(sub.id!)}
                >
                  {actionLabel}
                </button>
              ) : null;

            return (
              <article
                key={key}
                className={`message-group${isSelf ? " is-self" : ""}${isEntering ? " is-entering" : ""}`}
                data-sub-key={key}
                data-sub-id={sub.id != null ? String(sub.id) : undefined}
                onAnimationEnd={isEntering ? () => onAnimationDone(key) : undefined}
              >
                <div className="message-meta">
                  {isSelf ? (
                    <>
                      {copyBtn}
                      {transBtn}
                      {timeStr && <time>{timeStr}</time>}
                      <span className="speaker-name">{info.name}</span>
                      <SourceIcon source={src} />
                    </>
                  ) : (
                    <>
                      <SourceIcon source={src} />
                      <span className="speaker-name">{info.name}</span>
                      {info.extra && <span>{info.extra}</span>}
                      {timeStr && <time>{timeStr}</time>}
                      {transBtn}
                      {copyBtn}
                    </>
                  )}
                </div>
                <div className="bubble">
                  <BubbleContent
                    originalText={sub.text || ""}
                    origLang={origLang}
                    origHint={origHint}
                    origStreamKey={streamKey}
                    translationsList={filteredTrans}
                    isTranslating={isTranslating}
                    hasFailed={hasFailed}
                    origStreaming={false}
                    displayMode={prefs.displayMode}
                    rubyEngine={rubyEngine}
                    rubyEnabled={rubyEnabled}
                    rubyScript={rubyScript}
                  />
                </div>
              </article>
            );
          })}
        </div>

        <div className="stage-partials" id="stage-partials">
          {visiblePartials.map((p) => {
            const src = p.source || "speaker";
            const isSelf = src === "microphone" || src === "chatbox";
            const info = speakerDisplayInfo(p, chatboxState, t);
            const pTrans: VisibleTranslation[] =
              p.translation &&
              (prefs.targetFilter === "all" ||
                !p.target_language ||
                p.target_language === prefs.targetFilter)
                ? [
                    {
                      target_language: p.target_language || "",
                      text: p.translation,
                      streaming: true,
                      groupCount: 0,
                    },
                  ]
                : [];
            const origHint = computeLanSubtitleRubyHint(src, null, translationState);
            const streamKey = `partial:${src}:${p.utterance_id}`;

            return (
              <article
                key={`${src}:${p.utterance_id}`}
                className={`message-group streaming-message${isSelf ? " is-self" : ""}`}
              >
                <div className="message-meta">
                  {isSelf ? (
                    <>
                      <span className="speaker-name">{info.name}</span>
                      <SourceIcon source={src} />
                    </>
                  ) : (
                    <>
                      <SourceIcon source={src} />
                      <span className="speaker-name">{info.name}</span>
                      {info.extra && <span>{info.extra}</span>}
                    </>
                  )}
                </div>
                <div className="bubble">
                  <BubbleContent
                    originalText={p.text || ""}
                    origLang={p.language}
                    origHint={origHint}
                    origStreamKey={streamKey}
                    translationsList={pTrans}
                    isTranslating={false}
                    hasFailed={false}
                    origStreaming={true}
                    displayMode={prefs.displayMode}
                    rubyEngine={rubyEngine}
                    rubyEnabled={rubyEnabled}
                    rubyScript={rubyScript}
                  />
                </div>
              </article>
            );
          })}
        </div>
      </div>
    </main>
  );
}

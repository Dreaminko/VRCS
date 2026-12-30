import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import type { JaRubyScript } from "../../shared/protocol/ruby.ts";
import { buildCompactGroups, contentLanguageTag, langLabel } from "../helpers.ts";
import type { CompactGroupItem } from "../helpers.ts";
import type { LanRubyEngine } from "../ruby.ts";
import { fitRecentCompactGroups } from "../scroll-guards.ts";
import type {
  CaptureStateSnapshot,
  ChatboxStateSnapshot,
  HostConfig,
  LanDisplayPrefs,
  LanSubtitle,
  PartialSubtitleEntry,
  TranslationStateSnapshot,
} from "../types.ts";
import { resolveRubyClassName, RubyRuns } from "./RubyText.tsx";
import { SourceIcon } from "./SourceIcon.tsx";

export interface CompactStageProps {
  visible: boolean;
  contentRef: RefObject<HTMLDivElement | null>;
  stackRef: RefObject<HTMLDivElement | null>;
  selectionFrozen: boolean;
  reflowTick: number;
  subtitles: LanSubtitle[];
  partials: ReadonlyMap<string, PartialSubtitleEntry>;
  translationPartials: ReadonlyMap<number, ReadonlyMap<string, string>>;
  translatingIds: ReadonlySet<number>;
  failedTranslations: ReadonlyMap<number, ReadonlySet<string>>;
  hostConfig: HostConfig;
  captureState: CaptureStateSnapshot;
  translationState: TranslationStateSnapshot | null;
  chatboxState: ChatboxStateSnapshot | null;
  prefs: LanDisplayPrefs;
  rubyEngine: LanRubyEngine;
  rubyEnabled: boolean;
  rubyScript: JaRubyScript;
  rubyVersion: number;
  compactPinnedBottom: boolean;
  onCompactAutoScroll: () => void;
  onSetCompactPinned: (pinned: boolean) => void;
}

function CompactGroupRow({
  group,
  isCurrent,
  displayMode,
  rubyEngine,
  rubyEnabled,
  rubyScript,
}: {
  group: CompactGroupItem;
  isCurrent: boolean;
  displayMode: LanDisplayPrefs["displayMode"];
  rubyEngine: LanRubyEngine;
  rubyEnabled: boolean;
  rubyScript: JaRubyScript;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en-US";

  const origRuby = group.origText
    ? resolveRubyClassName(
        group.origText,
        rubyEngine,
        rubyEnabled,
        rubyScript,
        group.origLang,
        group.origHint,
        group.origStreaming ? group.key : null,
      )
    : { hasRuby: false, reserved: false, runs: null };
  const origRubyCls = origRuby.hasRuby ? "vrcs-has-ruby" : origRuby.reserved ? "vrcs-ruby-reserved" : "";
  const origLangTag = contentLanguageTag(group.origLang || group.origHint) || undefined;

  const showLangTag = group.translations.length > 1;
  const transItems = group.translations.map((tr) => {
    const streamKey = tr.streaming ? `tr:${group.key}:${tr.target_language}` : null;
    const r = resolveRubyClassName(tr.text, rubyEngine, rubyEnabled, rubyScript, tr.target_language, null, streamKey);
    const cls = r.hasRuby ? "vrcs-has-ruby" : r.reserved ? "vrcs-ruby-reserved" : "";
    const langTag = contentLanguageTag(tr.target_language) || undefined;
    return {
      key: tr.target_language,
      cls,
      langTag,
      tag: showLangTag ? langLabel(tr.target_language, locale) : null,
      text: tr.text,
      runs: r.runs,
      streaming: tr.streaming,
    };
  });

  const pendingLine = !transItems.length && group.isTranslating ? (
    <p className="compact-secondary">
      {t("lanDisplay.translating")}
      <span className="streaming-ellipsis" aria-hidden="true">…</span>
    </p>
  ) : !transItems.length && group.hasFailed ? (
    <p className="compact-secondary caption-error">{t("lanDisplay.transFailed")}</p>
  ) : null;

  let lines = null;
  if (displayMode === "translation_only") {
    if (transItems.length) {
      lines = transItems.map((item) => (
        <p key={item.key} className={`compact-primary ${item.cls}`.trim()} lang={item.langTag}>
          {item.tag && <span className="trans-lang-tag">{item.tag}</span>}
          <RubyRuns text={item.text} runs={item.runs} streaming={item.streaming} />
        </p>
      ));
    } else {
      lines = (
        <>
          {group.origText && (
            <p className={`compact-secondary ${origRubyCls}`.trim()} lang={origLangTag}>
              <RubyRuns text={group.origText} runs={origRuby.runs} streaming={group.origStreaming} />
            </p>
          )}
          {pendingLine}
        </>
      );
    }
  } else if (displayMode === "original_first") {
    lines = (
      <>
        {group.origText && (
          <p className={`compact-primary ${origRubyCls}`.trim()} lang={origLangTag}>
            <RubyRuns text={group.origText} runs={origRuby.runs} streaming={group.origStreaming} />
          </p>
        )}
        {transItems.map((item) => (
          <p key={item.key} className={`compact-secondary ${item.cls}`.trim()} lang={item.langTag}>
            {item.tag && <span className="trans-lang-tag">{item.tag}</span>}
            <RubyRuns text={item.text} runs={item.runs} streaming={item.streaming} />
          </p>
        ))}
        {pendingLine}
      </>
    );
  } else if (transItems.length) {
    lines = (
      <>
        {transItems.map((item) => (
          <p key={item.key} className={`compact-primary ${item.cls}`.trim()} lang={item.langTag}>
            {item.tag && <span className="trans-lang-tag">{item.tag}</span>}
            <RubyRuns text={item.text} runs={item.runs} streaming={item.streaming} />
          </p>
        ))}
        {group.origText && (
          <p className={`compact-secondary ${origRubyCls}`.trim()} lang={origLangTag}>
            <RubyRuns text={group.origText} runs={origRuby.runs} streaming={group.origStreaming} />
          </p>
        )}
      </>
    );
  } else {
    lines = (
      <>
        {group.origText && (
          <p className={`compact-primary ${origRubyCls}`.trim()} lang={origLangTag}>
            <RubyRuns text={group.origText} runs={origRuby.runs} streaming={group.origStreaming} />
          </p>
        )}
        {pendingLine}
      </>
    );
  }

  return (
    <div
      className={`compact-subtitle-row ${isCurrent ? "compact-subtitle-current" : "compact-subtitle-history"}`}
    >
      <div className="compact-speaker">
        <SourceIcon source={group.source} />
        <span>{group.speakerLabel}</span>
      </div>
      {lines}
    </div>
  );
}

export function CompactStage({
  visible,
  contentRef,
  stackRef,
  selectionFrozen,
  reflowTick,
  subtitles,
  partials,
  translationPartials,
  translatingIds,
  failedTranslations,
  hostConfig,
  captureState,
  translationState,
  chatboxState,
  prefs,
  rubyEngine,
  rubyEnabled,
  rubyScript,
  rubyVersion,
  compactPinnedBottom,
  onCompactAutoScroll,
  onSetCompactPinned,
}: CompactStageProps) {
  const { t } = useTranslation();
  const measureRef = useRef<HTMLDivElement | null>(null);
  const [fitCount, setFitCount] = useState(1);

  const isScroll = prefs.compactScrollMode === "scroll";

  const liveGroups = useMemo(
    () =>
      buildCompactGroups({
        subtitles,
        partials,
        hostConfig,
        prefs,
        translationState,
        chatboxState,
        translationPartials,
        translatingIds,
        failedTranslations,
        t,
      }),
    [
      subtitles,
      partials,
      hostConfig,
      prefs,
      translationState,
      chatboxState,
      translationPartials,
      translatingIds,
      failedTranslations,
      t,
    ],
  );

  // Freeze displayed groups while user has an active text selection inside compact stage
  const frozenGroupsRef = useRef<CompactGroupItem[]>(liveGroups);
  if (!selectionFrozen) {
    frozenGroupsRef.current = liveGroups;
  }
  const groups = selectionFrozen ? frozenGroupsRef.current : liveGroups;

  useLayoutEffect(() => {
    if (!visible || selectionFrozen) return;
    const contentEl = contentRef.current;
    const stackEl = stackRef.current;
    const measureEl = measureRef.current;
    if (!contentEl || !stackEl) return;

    if (isScroll) {
      if (compactPinnedBottom) {
        onCompactAutoScroll();
      } else if (stackEl.scrollHeight - stackEl.clientHeight <= 1) {
        onSetCompactPinned(true);
      }
      return;
    }

    if (!groups.length || !measureEl) return;
    const availH = contentEl.clientHeight;
    const heights = Array.from(measureEl.children).map(
      (child) => (child as HTMLElement).offsetHeight,
    );
    const nextFit = availH > 0 ? fitRecentCompactGroups(heights, availH, 14) : 1;
    setFitCount((prev) => (prev === nextFit ? prev : nextFit));

    if (stackEl.scrollHeight > stackEl.clientHeight) {
      stackEl.scrollTop = stackEl.scrollHeight;
    }
  }, [
    visible,
    selectionFrozen,
    isScroll,
    groups,
    prefs.compactFontSize,
    prefs.displayMode,
    rubyVersion,
    reflowTick,
    compactPinnedBottom,
    contentRef,
    stackRef,
    onCompactAutoScroll,
    onSetCompactPinned,
  ]);

  const displayedGroups = isScroll ? groups : groups.slice(-fitCount);

  return (
    <section className="compact-stage" id="compact-stage" hidden={!visible}>
      <div className="compact-content" id="compact-content" ref={contentRef}>
        <div
          className={`compact-subtitle-stack${isScroll ? " compact-scrollable" : ""}`}
          id="compact-stack"
          ref={stackRef}
        >
          {displayedGroups.length === 0 ? (
            <div className="compact-subtitle-row compact-subtitle-current">
              <p className="compact-primary compact-placeholder">
                {captureState.capture_running
                  ? t("lanDisplay.emptyTitle")
                  : t("lanDisplay.statusStandby")}
              </p>
            </div>
          ) : (
            displayedGroups.map((g, idx) => (
              <CompactGroupRow
                key={g.key}
                group={g}
                isCurrent={idx === displayedGroups.length - 1}
                displayMode={prefs.displayMode}
                rubyEngine={rubyEngine}
                rubyEnabled={rubyEnabled}
                rubyScript={rubyScript}
              />
            ))
          )}
        </div>

        <div
          className="compact-measurements"
          id="compact-measurements"
          ref={measureRef}
          aria-hidden="true"
        >
          {visible &&
            !isScroll &&
            groups.map((g, idx) => (
              <CompactGroupRow
                key={g.key}
                group={g}
                isCurrent={idx === groups.length - 1}
                displayMode={prefs.displayMode}
                rubyEngine={rubyEngine}
                rubyEnabled={rubyEnabled}
                rubyScript={rubyScript}
              />
            ))}
        </div>
      </div>
    </section>
  );
}

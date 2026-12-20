import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import type { TFunction } from "i18next";
import {
  Check,
  Clock,
  Copy,
  Globe2,
  LoaderCircle,
  MessageSquareQuote,
  RotateCw,
  ScrollText,
  Settings2,
  Subtitles,
  Timer,
  Users,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { conversationTime, timestamp } from "../shared/app-utils";
import { useTimeFormat } from "../shared/useTimeFormat";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { useSpeakerIdentities } from "../subtitles/speaker-state";
import type { SpeakerIdentity } from "../subtitles/types";
import type {
  ConversationPreview,
  ConversationSummary,
} from "./conversations";
import { ConversationIconView } from "./ConversationSidebarItems";

export type ConversationHoverAnchor = {
  conversationId: string;
  rect: {
    top: number;
    bottom: number;
    left: number;
    right: number;
    height: number;
  };
};

const CARD_WIDTH = 324;
const CARD_GAP = 10;
const VIEWPORT_MARGIN = 12;
const MAX_VISIBLE_PLAYERS = 8;
const MAX_VISIBLE_WORLDS = 3;

function formatDurationText(
  startedAt: string,
  endedAt: string | null,
  updatedAt: string,
  t: TFunction,
): string | null {
  const startMs = Date.parse(startedAt);
  const endMs = Date.parse(endedAt || updatedAt);
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs) || endMs <= startMs) return null;
  const totalMinutes = Math.floor((endMs - startMs) / 60_000);
  if (totalMinutes < 1) return t("conversations.hover.durationLessThanMinute");
  if (totalMinutes < 60) return t("conversations.hover.durationMinutes", { count: totalMinutes });
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return t("conversations.hover.durationHours", { hours, minutes });
}

function sameCalendarDay(leftIso: string, rightIso: string): boolean {
  const left = new Date(leftIso);
  const right = new Date(rightIso);
  return !Number.isNaN(left.getTime())
    && !Number.isNaN(right.getTime())
    && left.toDateString() === right.toDateString();
}

export function ConversationHoverCard({
  conversation,
  anchorRect,
  preview,
  loading,
  error,
  closing,
  titleConfigured,
  onPointerEnter,
  onPointerLeave,
  onSelectPlayer,
  onGenerateSummary,
  onOpenTitleSettings,
}: {
  conversation: ConversationSummary;
  anchorRect: ConversationHoverAnchor["rect"];
  preview: ConversationPreview | null;
  loading: boolean;
  error: boolean;
  closing: boolean;
  titleConfigured: boolean;
  onPointerEnter: () => void;
  onPointerLeave: () => void;
  onSelectPlayer: (conversationId: string, speakerId: string) => void;
  onGenerateSummary: (id: string, regenerate: boolean) => Promise<void>;
  onOpenTitleSettings: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const { timeFormatPreference } = useTimeFormat();
  const bodyRef = useRef<HTMLDivElement>(null);
  const prevAnchorRef = useRef<{ id: string; top: number } | null>(null);
  const [copied, setCopied] = useState(false);
  const [worldsExpanded, setWorldsExpanded] = useState(false);
  const [playersExpanded, setPlayersExpanded] = useState(false);
  const [visible, setVisible] = useState(false);
  const [settled, setSettled] = useState(false);
  const [layout, setLayout] = useState<{
    top: number;
    left: number;
    width: number;
    height: number | null;
    maxHeight: number;
    arrowTop: number;
  }>(() => ({
    top: Math.max(VIEWPORT_MARGIN, anchorRect.top),
    left: anchorRect.right + CARD_GAP,
    width: CARD_WIDTH,
    height: null,
    maxHeight: Math.max(200, window.innerHeight - VIEWPORT_MARGIN * 2),
    arrowTop: Math.max(18, anchorRect.height / 2),
  }));

  const switchShift = prevAnchorRef.current && prevAnchorRef.current.id !== conversation.id
    ? (anchorRect.top > prevAnchorRef.current.top + 4
      ? 5
      : anchorRect.top < prevAnchorRef.current.top - 4
        ? -5
        : 0)
    : 0;

  useEffect(() => {
    setCopied(false);
  }, [conversation.id, conversation.summaryText]);

  useEffect(() => {
    setWorldsExpanded(false);
    setPlayersExpanded(false);
  }, [conversation.id]);

  useEffect(() => {
    if (closing) {
      setVisible(false);
      return;
    }
    let frame2 = 0;
    const frame1 = window.requestAnimationFrame(() => {
      setVisible(true);
      frame2 = window.requestAnimationFrame(() => setSettled(true));
    });
    return () => {
      window.cancelAnimationFrame(frame1);
      if (frame2) window.cancelAnimationFrame(frame2);
    };
  }, [closing]);

  const speakerSeed = useMemo<SpeakerIdentity[]>(() => (
    (preview?.players ?? [])
      .filter((player) => Boolean(player.speaker_id))
      .map((player) => ({
        id: player.speaker_id!,
        index: 0,
        display_name: player.display_name ?? undefined,
        user_id: player.user_id ?? undefined,
      }))
  ), [preview?.players]);
  const liveSpeakers = useSpeakerIdentities(speakerSeed);
  const liveSpeakerNames = useMemo(
    () => new Map(liveSpeakers.map((item) => [item.id, item.display_name])),
    [liveSpeakers],
  );

  const updatePositionRef = useRef<() => void>(() => {});
  updatePositionRef.current = () => {
    const body = bodyRef.current;
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;
    const width = Math.min(CARD_WIDTH, Math.max(240, viewportWidth - anchorRect.right - CARD_GAP - VIEWPORT_MARGIN));
    const left = Math.min(anchorRect.right + CARD_GAP, viewportWidth - width - VIEWPORT_MARGIN);
    const maxHeight = Math.max(180, viewportHeight - VIEWPORT_MARGIN * 2);
    const naturalHeight = body?.offsetHeight ?? 0;
    const measuredHeight = naturalHeight > 0
      ? Math.min(naturalHeight, maxHeight)
      : Math.min(240, maxHeight);
    const nextHeight = naturalHeight > 0 ? measuredHeight : null;
    const anchorCenterY = anchorRect.top + anchorRect.height / 2;
    const idealTop = anchorCenterY - Math.min(measuredHeight * 0.35, 96);
    const top = Math.max(
      VIEWPORT_MARGIN,
      Math.min(idealTop, viewportHeight - measuredHeight - VIEWPORT_MARGIN),
    );
    const arrowTop = Math.max(18, Math.min(anchorCenterY - top, measuredHeight - 18));
    setLayout((current) => (
      current.top === top
      && current.left === left
      && current.width === width
      && current.height === nextHeight
      && current.maxHeight === maxHeight
      && current.arrowTop === arrowTop
        ? current
        : { top, left, width, height: nextHeight, maxHeight, arrowTop }
    ));
  };

  useLayoutEffect(() => {
    prevAnchorRef.current = { id: conversation.id, top: anchorRect.top };
    updatePositionRef.current();
  }, [anchorRect, conversation.id, conversation.summaryText, conversation.summaryStatus, loading, playersExpanded, preview, worldsExpanded]);

  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!body || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => updatePositionRef.current());
    observer.observe(body);
    return () => observer.disconnect();
  }, []);

  const startTimeText = conversationTime(
    conversation.startedAt,
    locale,
    t("date.today"),
    t("date.yesterday"),
    timeFormatPreference,
  );
  const endTimestamp = conversation.endedAt || conversation.updatedAt;
  const timeRangeText = endTimestamp && endTimestamp !== conversation.startedAt
    ? sameCalendarDay(conversation.startedAt, endTimestamp)
      ? `${startTimeText} – ${timestamp(endTimestamp, locale, timeFormatPreference)}`
      : `${startTimeText} – ${conversationTime(endTimestamp, locale, t("date.today"), t("date.yesterday"), timeFormatPreference)}`
    : startTimeText;
  const durationText = formatDurationText(
    conversation.startedAt,
    conversation.endedAt,
    conversation.updatedAt,
    t,
  );

  const players = preview?.players ?? [];
  const hasMorePlayers = players.length > MAX_VISIBLE_PLAYERS;
  const visiblePlayers = playersExpanded ? players : players.slice(0, MAX_VISIBLE_PLAYERS);
  const overflowPlayers = Math.max(0, (preview?.total_player_count ?? players.length) - visiblePlayers.length);
  const worlds = preview?.worlds ?? [];
  const hasMoreWorlds = worlds.length > MAX_VISIBLE_WORLDS;
  const visibleWorlds = worldsExpanded ? worlds : worlds.slice(0, MAX_VISIBLE_WORLDS);
  const overflowWorlds = Math.max(0, worlds.length - visibleWorlds.length);
  const summaryGenerating = conversation.summaryStatus === "pending" || conversation.summaryStatus === "running";
  const canGenerateSummary = conversation.subtitleCount > 0;

  const copySummary = async () => {
    if (!conversation.summaryText) return;
    try {
      await navigator.clipboard.writeText(conversation.summaryText);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard write may fail if document lost focus.
    }
  };

  return createPortal(
    <div
      className={[
        "conversation-hover-card",
        visible ? "visible" : "",
        settled ? "settled" : "",
        closing ? "closing" : "",
      ].filter(Boolean).join(" ")}
      role="region"
      aria-label={conversation.title}
      style={{
        top: layout.top,
        left: layout.left,
        width: layout.width,
        "--hover-card-arrow-top": `${layout.arrowTop}px`,
      } as CSSProperties}
      onPointerEnter={onPointerEnter}
      onPointerLeave={onPointerLeave}
      onPointerDown={(event) => event.stopPropagation()}
    >
      <div
        className="conversation-hover-clip"
        style={{
          height: layout.height ?? undefined,
          maxHeight: layout.maxHeight,
        }}
      >
        <div
          ref={bodyRef}
          className="conversation-hover-body"
          style={{ maxHeight: layout.maxHeight }}
        >
          <div
            key={conversation.id}
            className="conversation-hover-content"
            style={{ "--hover-content-shift": `${switchShift}px` } as CSSProperties}
          >
            <div className="conversation-hover-header">
        <div className="conversation-hover-title-row">
          <ConversationIconView icon={conversation.icon} size={16} />
          <strong>{conversation.title}</strong>
          {conversation.active && (
            <span className="conversation-hover-live-badge">
              <i aria-hidden="true" />
              {t("conversations.current")}
            </span>
          )}
        </div>
        <div className="conversation-hover-meta">
          <span className="conversation-hover-meta-item">
            <Clock size={11} aria-hidden="true" />
            <span>{timeRangeText}</span>
          </span>
          {durationText && (
            <span className="conversation-hover-meta-item">
              <Timer size={11} aria-hidden="true" />
              <span>{durationText}</span>
            </span>
          )}
          <span className="conversation-hover-meta-item">
            <Subtitles size={11} aria-hidden="true" />
            <span>{t("conversations.subtitleCount", { count: conversation.subtitleCount })}</span>
          </span>
        </div>
      </div>

      {worlds.length > 0 && (
        <div className="conversation-hover-section">
          <div className="conversation-hover-section-head">
            <span className="conversation-hover-section-label">
              <Globe2 size={13} aria-hidden="true" />
              {t("conversations.hover.worlds")}
              <em>({worlds.length})</em>
            </span>
          </div>
          <div className="conversation-hover-worlds">
            {visibleWorlds.map((world) => (
              <span key={world} className="conversation-hover-world-pill">
                <span>{world}</span>
              </span>
            ))}
            {hasMoreWorlds && (
              <button
                type="button"
                className="conversation-hover-overflow-pill"
                aria-expanded={worldsExpanded}
                data-tooltip={worldsExpanded ? undefined : t("conversations.hover.showAll")}
                onClick={() => setWorldsExpanded((current) => !current)}
              >
                {worldsExpanded ? t("conversations.hover.collapse") : `+${overflowWorlds}`}
              </button>
            )}
          </div>
        </div>
      )}

      <div className="conversation-hover-section">
        <div className="conversation-hover-section-head">
          <span className="conversation-hover-section-label">
            <Users size={13} aria-hidden="true" />
            {t("conversations.hover.players")}
            {preview && preview.total_player_count > 0 && (
              <em>({preview.total_player_count})</em>
            )}
          </span>
        </div>
        {loading && !preview ? (
          <div className="conversation-hover-skeleton" aria-hidden="true">
            <span />
            <span />
            <span />
          </div>
        ) : error && !preview ? (
          <p className="conversation-hover-muted">{t("conversations.hover.previewFailed")}</p>
        ) : visiblePlayers.length > 0 ? (
          <div className="conversation-hover-players">
            {visiblePlayers.map((player) => {
              const liveName = player.speaker_id ? liveSpeakerNames.get(player.speaker_id) : undefined;
              const label = liveName || player.display_name || player.user_id || player.key;
              return (
                <button
                  key={player.key}
                  type="button"
                  className="conversation-hover-player-chip"
                  data-tooltip={t("conversations.hover.searchPlayer", { name: label })}
                  onClick={() => onSelectPlayer(conversation.id, player.search_key)}
                >
                  <span className="conversation-hover-player-name">{label}</span>
                  <span className="conversation-hover-player-count">{player.subtitle_count}</span>
                </button>
              );
            })}
            {hasMorePlayers ? (
              <>
                {playersExpanded && overflowPlayers > 0 && (
                  <span className="conversation-hover-overflow-pill">+{overflowPlayers}</span>
                )}
                <button
                  type="button"
                  className="conversation-hover-overflow-pill"
                  aria-expanded={playersExpanded}
                  data-tooltip={playersExpanded ? undefined : t("conversations.hover.showAll")}
                  onClick={() => setPlayersExpanded((current) => !current)}
                >
                  {playersExpanded ? t("conversations.hover.collapse") : `+${overflowPlayers}`}
                </button>
              </>
            ) : overflowPlayers > 0 ? (
              <span className="conversation-hover-overflow-pill">+{overflowPlayers}</span>
            ) : null}
          </div>
        ) : preview && preview.unidentified_speaker_count > 0 ? null : (
          <p className="conversation-hover-muted">{t("conversations.hover.noPlayers")}</p>
        )}
        {preview && preview.unidentified_speaker_count > 0 && (
          <p className="conversation-hover-muted">
            {t("conversations.hover.unidentifiedSpeakers", { count: preview.unidentified_speaker_count })}
          </p>
        )}
      </div>

      <div className="conversation-hover-section conversation-hover-summary-section">
        <div className="conversation-hover-section-head">
          <span className="conversation-hover-section-label">
            <ScrollText size={13} aria-hidden="true" />
            {t("conversations.hover.summary")}
          </span>
          <div className="conversation-hover-actions">
            {conversation.summaryText && (
              <button
                type="button"
                className={`conversation-hover-action-button${copied ? " copied" : ""}`}
                aria-label={t(copied ? "conversations.hover.copied" : "conversations.hover.copySummary")}
                data-tooltip={t(copied ? "conversations.hover.copied" : "conversations.hover.copySummary")}
                onClick={() => void copySummary()}
              >
                {copied ? <Check size={13} /> : <Copy size={13} />}
              </button>
            )}
            {canGenerateSummary && (
              titleConfigured ? (
                conversation.summaryText ? (
                  <button
                    type="button"
                    className="conversation-hover-action-button"
                    disabled={summaryGenerating}
                    aria-label={t(
                      summaryGenerating
                        ? "conversations.hover.summaryGenerating"
                        : "conversations.hover.regenerateSummary",
                    )}
                    data-tooltip={t(
                      summaryGenerating
                        ? "conversations.hover.summaryGenerating"
                        : "conversations.hover.regenerateSummary",
                    )}
                    onClick={() => void onGenerateSummary(conversation.id, true)}
                  >
                    {summaryGenerating ? <LoaderCircle className="spinning" size={13} /> : <RotateCw size={13} />}
                  </button>
                ) : (
                  <button
                    type="button"
                    className="conversation-hover-generate-pill"
                    disabled={summaryGenerating}
                    onClick={() => void onGenerateSummary(conversation.id, false)}
                  >
                    {summaryGenerating && <LoaderCircle className="spinning" size={12} />}
                    <span>{t(summaryGenerating ? "conversations.hover.summaryGenerating" : "conversations.hover.generateSummary")}</span>
                  </button>
                )
              ) : (
                <button
                  type="button"
                  className="conversation-hover-action-button"
                  aria-label={t("conversations.titleSettings")}
                  data-tooltip={t("conversations.titleSettings")}
                  onClick={onOpenTitleSettings}
                >
                  <Settings2 size={13} />
                </button>
              )
            )}
          </div>
        </div>
        <div className="conversation-hover-summary-body">
          {conversation.summaryText && (
            <div className={`conversation-hover-summary-card${summaryGenerating ? " is-updating" : ""}`}>
              <p className="conversation-hover-summary-text">{conversation.summaryText}</p>
            </div>
          )}
          {conversation.summaryStatus === "failed" && (
            <InlineAlert tone="error" compact className="conversation-hover-alert">
              {t(`errors.${conversation.summaryError ?? "conversations.summary_service_failed"}`)}
            </InlineAlert>
          )}
          {!conversation.summaryText && summaryGenerating && (
            <div className="conversation-hover-summary-status" role="status">
              <LoaderCircle className="spinning" size={13} aria-hidden="true" />
              <span>{t("conversations.hover.summaryGenerating")}</span>
            </div>
          )}
          {!conversation.summaryText && !summaryGenerating && conversation.summaryStatus !== "failed" && (
            preview?.recent_excerpt ? (
              <div className="conversation-hover-excerpt">
                <span className="conversation-hover-excerpt-label">
                  <MessageSquareQuote size={11} aria-hidden="true" />
                  {t("conversations.hover.recentExcerpt")}
                </span>
                <p>
                  {preview.recent_excerpt.speaker_name && (
                    <strong>{preview.recent_excerpt.speaker_name}: </strong>
                  )}
                  {preview.recent_excerpt.text}
                </p>
                {preview.recent_excerpt.translation && (
                  <p className="conversation-hover-excerpt-translation">{preview.recent_excerpt.translation}</p>
                )}
              </div>
            ) : (
              <p className="conversation-hover-muted">{t("conversations.hover.summaryEmpty")}</p>
            )
          )}
            </div>
          </div>
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}

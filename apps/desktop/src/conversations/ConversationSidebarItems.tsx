import { memo, useEffect, useRef } from "react";
import type { RefObject } from "react";
import {
  Bookmark,
  Coffee,
  Gamepad2,
  Globe,
  GraduationCap,
  Heart,
  Headphones,
  Languages,
  LoaderCircle,
  MessageSquareText,
  Mic,
  Music,
  Sparkles,
  Star,
  Trophy,
  Users,
  Video,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";

import { conversationTime } from "../shared/app-utils";
import { isImeComposingEvent } from "../shared/lib/ime";
import { useTimeFormat } from "../shared/useTimeFormat";
import type { ConversationIcon, ConversationSummary } from "./conversations";

const ICONS: Record<ConversationIcon, LucideIcon> = {
  message: MessageSquareText,
  game: Gamepad2,
  headphones: Headphones,
  languages: Languages,
  study: GraduationCap,
  users: Users,
  bookmark: Bookmark,
  sparkles: Sparkles,
  mic: Mic,
  music: Music,
  video: Video,
  globe: Globe,
  heart: Heart,
  star: Star,
  coffee: Coffee,
  trophy: Trophy,
};

export const ConversationRow = memo(function ConversationRow({
  rowRef,
  dataIndex,
  conversation,
  active = false,
  selected,
  editing,
  editDraft,
  actionsOpen,
  onDraftChange,
  onCommitRename,
  onCancelRename,
  onSelect,
  onOpenActions,
  onHoverStart,
  onHoverEnd,
}: {
  rowRef?: (node: HTMLElement | null) => void;
  dataIndex?: number;
  conversation: ConversationSummary;
  active?: boolean;
  selected: boolean;
  editing: boolean;
  editDraft: string;
  actionsOpen: boolean;
  onDraftChange: (value: string) => void;
  onCommitRename: (id: string) => void;
  onCancelRename: () => void;
  onSelect: (id: string) => void;
  onOpenActions: (
    conversation: ConversationSummary,
    target: HTMLButtonElement,
    clientX: number,
    clientY: number,
  ) => void;
  onHoverStart?: (conversationId: string, target: HTMLElement, pointerType: string) => void;
  onHoverEnd?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const { timeFormatPreference } = useTimeFormat();
  const inputRef = useRef<HTMLInputElement>(null);
  const cancelEditRef = useRef(false);

  useEffect(() => {
    if (!editing) return;
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [editing]);

  return (
    <div
      ref={rowRef}
      data-index={dataIndex}
      className={`conversation-item ${selected ? "selected" : ""} ${editing ? "editing" : ""}`}
    >
      {editing ? (
        <div className="conversation-rename-row">
          <ConversationIconView icon={conversation.icon} size={16} />
          <input
            ref={inputRef}
            value={editDraft}
            maxLength={40}
            aria-label={t("conversations.editTitle")}
            aria-invalid={!editDraft.trim()}
            onChange={(event) => onDraftChange(event.target.value)}
            onBlur={() => {
              if (cancelEditRef.current) {
                cancelEditRef.current = false;
                return;
              }
              if (editDraft.trim()) onCommitRename(conversation.id);
              else onCancelRename();
            }}
            onKeyDown={(event) => {
              if (isImeComposingEvent(event)) return;
              if (event.key === "Enter" && editDraft.trim()) {
                event.preventDefault();
                onCommitRename(conversation.id);
              } else if (event.key === "Escape") {
                event.preventDefault();
                cancelEditRef.current = true;
                onCancelRename();
              }
            }}
          />
        </div>
      ) : (
        <button
          className="conversation-button"
          type="button"
          aria-current={selected ? "true" : undefined}
          aria-haspopup="menu"
          aria-expanded={actionsOpen}
          onClick={() => {
            onHoverEnd?.();
            onSelect(conversation.id);
          }}
          onPointerEnter={(event) => onHoverStart?.(conversation.id, event.currentTarget, event.pointerType)}
          onPointerLeave={() => onHoverEnd?.()}
          onContextMenu={(event) => {
            event.preventDefault();
            const rect = event.currentTarget.getBoundingClientRect();
            const openedFromKeyboard = event.clientX === 0 && event.clientY === 0;
            onOpenActions(
              conversation,
              event.currentTarget,
              openedFromKeyboard ? rect.left + 24 : event.clientX,
              openedFromKeyboard ? rect.top + 24 : event.clientY,
            );
          }}
          onKeyDown={(event) => {
            if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
            event.preventDefault();
            const rect = event.currentTarget.getBoundingClientRect();
            onOpenActions(conversation, event.currentTarget, rect.left + 24, rect.top + 24);
          }}
        >
          <span className="conversation-button-title">
            <ConversationIconView icon={conversation.icon} size={16} />
            <strong>{conversation.title}</strong>
            {(conversation.titleStatus === "pending" || conversation.titleStatus === "running") &&
              <LoaderCircle className="spinning" size={14} role="status" aria-label={t("conversations.titleGenerating")} />}
            {active && <i aria-label={t("conversations.current")} />}
          </span>
          <span className="conversation-button-meta">
            <time>{conversationTime(conversation.updatedAt || conversation.startedAt, locale, t("date.today"), t("date.yesterday"), timeFormatPreference)}</time>
            <span>{t("conversations.subtitleCount", { count: conversation.subtitleCount })}</span>
          </span>
        </button>
      )}
    </div>
  );
});

export const RailConversationButton = memo(function RailConversationButton({
  rowRef,
  dataIndex,
  conversation,
  active,
  selected,
  locale,
  onSelect,
  onShowTooltip,
  onHideTooltip,
  onHoverStart,
  onHoverEnd,
}: {
  rowRef?: (node: HTMLElement | null) => void;
  dataIndex?: number;
  conversation: ConversationSummary;
  active: boolean;
  selected: boolean;
  locale: string;
  onSelect: (id: string) => void;
  onShowTooltip: (
    target: HTMLButtonElement,
    title: string,
    detail?: string,
    current?: boolean,
    keyboard?: boolean,
  ) => void;
  onHideTooltip: () => void;
  onHoverStart?: (conversationId: string, target: HTMLElement, pointerType: string) => void;
  onHoverEnd?: () => void;
}) {
  const { t } = useTranslation();
  const { timeFormatPreference } = useTimeFormat();
  const time = conversationTime(
    conversation.updatedAt || conversation.startedAt,
    locale,
    t("date.today"),
    t("date.yesterday"),
    timeFormatPreference,
  );
  const generating = conversation.titleStatus === "pending" || conversation.titleStatus === "running";
  const detail = generating ? `${time} · ${t("conversations.titleGenerating")}` : time;
  return (
    <button
      ref={rowRef}
      data-index={dataIndex}
      className={`sidebar-icon-button sidebar-rail-conversation ${selected ? "active" : ""}`}
      type="button"
      aria-label={t("conversations.viewNamed", { title: conversation.title, time: detail })}
      aria-current={selected ? "true" : undefined}
      onPointerEnter={(event) => {
        if (onHoverStart) onHoverStart(conversation.id, event.currentTarget, event.pointerType);
        else onShowTooltip(event.currentTarget, conversation.title, detail, active);
      }}
      onPointerLeave={() => {
        if (onHoverEnd) onHoverEnd();
        else onHideTooltip();
      }}
      onFocus={(event) => onShowTooltip(event.currentTarget, conversation.title, detail, active, event.currentTarget.matches(":focus-visible"))}
      onBlur={onHideTooltip}
      onClick={() => onSelect(conversation.id)}
    >
      <ConversationIconView icon={conversation.icon} size={18} />
      {active && <i aria-label={t("conversations.current")} />}
    </button>
  );
});

export function ConversationIconView({ icon, size }: {
  icon: ConversationIcon;
  size: number;
}) {
  const Icon = ICONS[icon];
  return <Icon size={size} />;
}

export function SidebarScrollFades({
  containerRef,
  top,
  bottom,
}: {
  containerRef?: RefObject<HTMLDivElement | null>;
  top: boolean;
  bottom: boolean;
}) {
  return (
    <div ref={containerRef} className="sidebar-scroll-fades" aria-hidden="true">
      <span
        className="sidebar-scroll-fade sidebar-scroll-fade-top"
        data-visible={top ? "true" : "false"}
      />
      <span
        className="sidebar-scroll-fade sidebar-scroll-fade-bottom"
        data-visible={bottom ? "true" : "false"}
      />
    </div>
  );
}

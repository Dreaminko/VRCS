import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { PanelLeftOpen, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useScrollEdges } from "../shared/hooks/use-scroll-edges";
import { useVirtualList } from "../shared/hooks/use-virtual-list";
import type { ConversationSummary } from "./conversations";
import { RailConversationButton, SidebarScrollFades } from "./ConversationSidebarItems";

type SidebarTooltip = {
  top: number;
  left: number;
  maxWidth: number;
  title: string;
  detail?: string;
  current?: boolean;
  keyboard: boolean;
  visible: boolean;
};

const TOOLTIP_HOVER_DELAY_MS = 180;
const TOOLTIP_SWITCH_DELAY_MS = 70;
const TOOLTIP_EXIT_MS = 110;
const RAIL_VIRTUALIZE_MIN_ITEMS = 50;
const RAIL_BUTTON_HEIGHT_PX = 40;
const RAIL_BUTTON_GAP_PX = 4;

export function CollapsedConversationSidebar({
  conversations,
  activeId,
  selectedId,
  onToggle,
  onNew,
  onSelect,
  onHoverStart,
  onHoverEnd,
  onScrollDismiss,
}: {
  conversations: ConversationSummary[];
  activeId?: string;
  selectedId?: string;
  onToggle: () => void;
  onNew: () => void;
  onSelect: (id: string) => void;
  onHoverStart?: (conversationId: string, target: HTMLElement, pointerType: string) => void;
  onHoverEnd?: () => void;
  onScrollDismiss?: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const [tooltip, setTooltip] = useState<SidebarTooltip | null>(null);
  const tooltipOpenRef = useRef(false);
  tooltipOpenRef.current = tooltip !== null;
  const tooltipTimerRef = useRef<number | null>(null);
  const tooltipHideTimerRef = useRef<number | null>(null);
  const tooltipFrameRef = useRef<number | null>(null);
  const railFadesRef = useRef<HTMLDivElement>(null);
  const railRef = useRef<HTMLDivElement>(null);
  const getRailScrollElement = useCallback(() => railRef.current, []);
  const estimateRailItemHeight = useCallback(() => RAIL_BUTTON_HEIGHT_PX, []);
  const getRailItemKey = useCallback(
    (index: number) => conversations[index]?.id ?? index,
    [conversations],
  );
  const virtualRail = useVirtualList({
    count: conversations.length,
    getScrollElement: getRailScrollElement,
    estimateSize: estimateRailItemHeight,
    getItemKey: getRailItemKey,
    gap: RAIL_BUTTON_GAP_PX,
    minItems: RAIL_VIRTUALIZE_MIN_ITEMS,
    initialViewportHeight: 600,
  });
  const railScrollEdges = useScrollEdges(
    railRef,
    `${conversations.length}:${activeId ?? ""}`,
    { targetRef: railFadesRef },
  );

  const clearTooltipTimer = useCallback(() => {
    if (tooltipTimerRef.current === null) return;
    window.clearTimeout(tooltipTimerRef.current);
    tooltipTimerRef.current = null;
  }, []);

  const clearTooltipHideTimer = useCallback(() => {
    if (tooltipHideTimerRef.current === null) return;
    window.clearTimeout(tooltipHideTimerRef.current);
    tooltipHideTimerRef.current = null;
  }, []);

  const clearTooltipFrame = useCallback(() => {
    if (tooltipFrameRef.current === null) return;
    window.cancelAnimationFrame(tooltipFrameRef.current);
    tooltipFrameRef.current = null;
  }, []);

  const hideTooltip = useCallback(() => {
    clearTooltipTimer();
    clearTooltipFrame();
    if (!tooltipOpenRef.current) {
      clearTooltipHideTimer();
      return;
    }
    clearTooltipHideTimer();
    setTooltip((current) => current ? { ...current, visible: false } : null);
    tooltipHideTimerRef.current = window.setTimeout(() => {
      setTooltip(null);
      tooltipHideTimerRef.current = null;
    }, TOOLTIP_EXIT_MS);
  }, [clearTooltipFrame, clearTooltipHideTimer, clearTooltipTimer]);

  const showTooltip = useCallback((
    target: HTMLButtonElement,
    title: string,
    detail?: string,
    current = false,
    keyboard = false,
  ) => {
    clearTooltipTimer();
    clearTooltipHideTimer();
    clearTooltipFrame();
    const reveal = () => {
      const rect = target.getBoundingClientRect();
      const left = rect.right + 10;
      setTooltip({
        top: Math.max(30, Math.min(
          rect.top + rect.height / 2,
          window.innerHeight - 30,
        )),
        left,
        maxWidth: Math.max(140, Math.min(240, window.innerWidth - left - 12)),
        title,
        detail,
        current,
        keyboard,
        visible: keyboard,
      });
      if (!keyboard) {
        tooltipFrameRef.current = window.requestAnimationFrame(() => {
          setTooltip((currentTooltip) => currentTooltip
            ? { ...currentTooltip, visible: true }
            : null);
          tooltipFrameRef.current = null;
        });
      }
      tooltipTimerRef.current = null;
    };
    if (keyboard) reveal();
    else {
      tooltipTimerRef.current = window.setTimeout(
        reveal,
        tooltipOpenRef.current ? TOOLTIP_SWITCH_DELAY_MS : TOOLTIP_HOVER_DELAY_MS,
      );
    }
  }, [clearTooltipFrame, clearTooltipHideTimer, clearTooltipTimer]);

  const handleRowSelect = useCallback((id: string) => {
    hideTooltip();
    onHoverEnd?.();
    onSelect(id);
  }, [hideTooltip, onHoverEnd, onSelect]);

  useEffect(() => () => {
    clearTooltipTimer();
    clearTooltipHideTimer();
    clearTooltipFrame();
  }, [clearTooltipFrame, clearTooltipHideTimer, clearTooltipTimer]);

  return (
    <>
      <div className="conversation-sidebar-collapsed-content">
        <button
          className="sidebar-icon-button"
          type="button"
          aria-label={t("conversations.expandSidebar")}
          aria-expanded="false"
          onPointerEnter={(event) => showTooltip(event.currentTarget, t("conversations.expandSidebar"))}
          onPointerLeave={hideTooltip}
          onFocus={(event) => showTooltip(event.currentTarget, t("conversations.expandSidebar"), undefined, false, event.currentTarget.matches(":focus-visible"))}
          onBlur={hideTooltip}
          onClick={onToggle}
        ><PanelLeftOpen size={19} /></button>
        <button
          className="sidebar-icon-button sidebar-new-icon"
          type="button"
          aria-label={t("conversations.create")}
          onPointerEnter={(event) => showTooltip(event.currentTarget, t("conversations.create"))}
          onPointerLeave={hideTooltip}
          onFocus={(event) => showTooltip(event.currentTarget, t("conversations.create"), undefined, false, event.currentTarget.matches(":focus-visible"))}
          onBlur={hideTooltip}
          onClick={() => {
            hideTooltip();
            onNew();
          }}
        ><Plus size={20} /></button>
        <div className="sidebar-rail-divider" />
        <div className="sidebar-rail-viewport">
          <div
            ref={railRef}
            className="sidebar-conversation-rail"
            data-virtualized={virtualRail.virtualized ? "true" : undefined}
            aria-label={t("conversations.recent")}
            onScroll={() => {
              hideTooltip();
              onScrollDismiss?.();
              railScrollEdges.update();
            }}
          >
            {virtualRail.segments.map((segment) => {
              if (segment.type === "spacer") {
                return (
                  <div
                    key={segment.key}
                    data-virtual-spacer="true"
                    aria-hidden="true"
                    style={{ width: "100%", height: segment.height, pointerEvents: "none" }}
                  />
                );
              }
              const conversation = conversations[segment.index];
              if (!conversation) return null;
              return (
                <RailConversationButton
                  key={conversation.id}
                  rowRef={virtualRail.measureElement}
                  dataIndex={segment.index}
                  conversation={conversation}
                  active={conversation.id === activeId}
                  selected={conversation.id === selectedId}
                  locale={locale}
                  onSelect={handleRowSelect}
                  onShowTooltip={showTooltip}
                  onHideTooltip={hideTooltip}
                  onHoverStart={onHoverStart}
                  onHoverEnd={onHoverEnd}
                />
              );
            })}
          </div>
          <SidebarScrollFades containerRef={railFadesRef} top={railScrollEdges.top} bottom={railScrollEdges.bottom} />
        </div>
      </div>
      {tooltip && createPortal(
        <div
          className={`sidebar-rail-tooltip ${tooltip.visible ? "visible" : ""} ${tooltip.keyboard ? "keyboard" : ""}`}
          role="tooltip"
          style={{
            top: tooltip.top,
            left: tooltip.left,
            maxWidth: tooltip.maxWidth,
          }}
        >
          <span className="sidebar-rail-tooltip-title">
            {tooltip.current && <i aria-hidden="true" />}
            <strong>{tooltip.title}</strong>
          </span>
          {tooltip.detail && <span className="sidebar-rail-tooltip-detail">{tooltip.detail}</span>}
        </div>,
        document.body,
      )}
    </>
  );
}

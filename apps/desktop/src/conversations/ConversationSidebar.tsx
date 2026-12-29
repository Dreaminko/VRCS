import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { MessageSquare, PanelLeftClose, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { useScrollEdges } from "../shared/hooks/use-scroll-edges";
import { useVirtualList } from "../shared/hooks/use-virtual-list";
import { Popconfirm } from "../shared/ui/Popconfirm";
import {
  sortConversationsByUpdatedAt,
  type ConversationIcon,
  type ConversationSummary,
} from "./conversations";
import type { ConversationExportFormat } from "./conversation-export";
import { useConversationSummaries } from "./conversation-store";
import {
  DEFAULT_CONVERSATION_SIDEBAR_WIDTH,
  MAX_CONVERSATION_SIDEBAR_WIDTH,
  MIN_CONVERSATION_SIDEBAR_WIDTH,
  normalizeConversationSidebarWidth,
} from "./conversation-sidebar-width";
import { CollapsedConversationSidebar } from "./CollapsedConversationSidebar";
import {
  ConversationActionsPopover,
  conversationActionsPosition,
  type ConversationActionsPosition,
} from "./ConversationActionsPopover";
import {
  ConversationHoverCard,
  type ConversationHoverAnchor,
} from "./ConversationHoverCard";
import { ConversationRow, SidebarScrollFades } from "./ConversationSidebarItems";
import { useConversationPreviewCache } from "./useConversationPreviewCache";
import { useConversationSidebarResize } from "./useConversationSidebarResize";

const HOVER_OPEN_DELAY_MS = 280;
const HOVER_FAST_SWEEP_DELAY_MS = 460;
const HOVER_FAST_VELOCITY_PX_PER_MS = 0.65;
const HOVER_SWITCH_DELAY_MS = 65;
const HOVER_CLOSE_DELAY_MS = 220;
const HOVER_EXIT_MS = 130;
const SIDEBAR_VIRTUALIZE_MIN_ITEMS = 50;
const SIDEBAR_ROW_ESTIMATE_PX = 58;
const SIDEBAR_ROW_GAP_PX = 3;
const EMPTY_PINNED_INDICES: readonly number[] = [];

type SidebarProps = {
  open: boolean;
  activeId?: string;
  selectedId?: string;
  width: number;
  onPreviewWidth?: (width: number) => void;
  onWidthChange: (width: number) => void;
  onResizeStateChange: (resizing: boolean) => void;
  onToggle: () => void;
  onNew: () => void;
  onSelect: (id: string) => void;
  onRename: (id: string, title: string) => void;
  onIconChange: (id: string, icon: ConversationIcon | null) => void;
  onResetCustomization: (id: string) => void;
  onDelete: (id: string) => Promise<void>;
  onExport?: (id: string, format: ConversationExportFormat) => Promise<boolean>;
  onGenerateTitle: (id: string, regenerate: boolean) => Promise<void>;
  onGenerateSummary: (id: string, regenerate: boolean) => Promise<void>;
  onSelectPlayer: (conversationId: string, speakerId: string) => void;
  titleConfigured: boolean;
  onOpenTitleSettings: () => void;
};


export const ConversationSidebar = memo(function ConversationSidebar({
  open,
  activeId,
  selectedId,
  width,
  onPreviewWidth,
  onWidthChange,
  onResizeStateChange,
  onToggle,
  onNew,
  onSelect,
  onRename,
  onIconChange,
  onResetCustomization,
  onDelete,
  onExport,
  onGenerateTitle,
  onGenerateSummary,
  onSelectPlayer,
  titleConfigured,
  onOpenTitleSettings,
}: SidebarProps) {
  const { t } = useTranslation();
  const conversations = useConversationSummaries();
  const previousSortedRef = useRef<ConversationSummary[]>([]);
  const sortedConversations = useMemo(() => {
    const next = sortConversationsByUpdatedAt(conversations, previousSortedRef.current);
    previousSortedRef.current = next;
    return next;
  }, [conversations]);
  const [actionsId, setActionsId] = useState<string | null>(null);
  const [actionsPopoverPosition, setActionsPopoverPosition] = useState<ConversationActionsPosition | null>(null);
  const [choosingIcon, setChoosingIcon] = useState(false);
  const [exportingId, setExportingId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const editDraftRef = useRef(editDraft);
  editDraftRef.current = editDraft;
  const [pendingDelete, setPendingDelete] = useState<ConversationSummary | null>(null);
  const [pendingReset, setPendingReset] = useState<ConversationSummary | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [hoverAnchor, setHoverAnchor] = useState<ConversationHoverAnchor | null>(null);
  const hoverMountedRef = useRef(false);
  const hoverOpenTimerRef = useRef<number | null>(null);
  const hoverCloseTimerRef = useRef<number | null>(null);
  const pointerSampleRef = useRef<{ x: number; y: number; time: number; speed: number } | null>(null);
  const actionsTriggerRef = useRef<HTMLButtonElement>(null);
  const listFadesRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const pinnedIndices = useMemo(() => {
    if (!open) return EMPTY_PINNED_INDICES;
    const pinnedIds = new Set<string>();
    if (editingId) pinnedIds.add(editingId);
    if (actionsId) pinnedIds.add(actionsId);
    if (pendingDelete) pinnedIds.add(pendingDelete.id);
    if (pendingReset) pinnedIds.add(pendingReset.id);
    if (pinnedIds.size === 0) return EMPTY_PINNED_INDICES;
    const indices: number[] = [];
    for (let index = 0; index < sortedConversations.length; index += 1) {
      const item = sortedConversations[index];
      if (item && pinnedIds.has(item.id)) {
        indices.push(index);
      }
    }
    return indices.length > 0 ? indices : EMPTY_PINNED_INDICES;
  }, [actionsId, editingId, open, pendingDelete, pendingReset, sortedConversations]);
  const getListScrollElement = useCallback(() => listRef.current, []);
  const estimateConversationRowHeight = useCallback(() => SIDEBAR_ROW_ESTIMATE_PX, []);
  const getConversationKey = useCallback(
    (index: number) => sortedConversations[index]?.id ?? index,
    [sortedConversations],
  );
  const virtualList = useVirtualList({
    count: sortedConversations.length,
    getScrollElement: getListScrollElement,
    estimateSize: estimateConversationRowHeight,
    getItemKey: getConversationKey,
    gap: SIDEBAR_ROW_GAP_PX,
    minItems: SIDEBAR_VIRTUALIZE_MIN_ITEMS,
    pinnedIndices,
    disabled: !open,
    initialViewportHeight: 600,
  });
  const listScrollEdges = useScrollEdges(
    listRef,
    `${open ? 1 : 0}:${sortedConversations.length}:${editingId ?? ""}`,
    { targetRef: listFadesRef },
  );

  const clearHoverTimers = useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      window.clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
    if (hoverCloseTimerRef.current !== null) {
      window.clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);

  const dismissHoverImmediate = useCallback(() => {
    clearHoverTimers();
    setHoverAnchor(null);
  }, [clearHoverTimers]);

  const cancelHoverClose = useCallback(() => {
    if (hoverCloseTimerRef.current !== null) {
      window.clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);

  const scheduleHoverClose = useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      window.clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
    cancelHoverClose();
    hoverCloseTimerRef.current = window.setTimeout(() => {
      hoverCloseTimerRef.current = null;
      setHoverAnchor(null);
    }, HOVER_CLOSE_DELAY_MS);
  }, [cancelHoverClose]);

  const closeActions = useCallback((restoreFocus = false) => {
    setActionsId(null);
    setChoosingIcon(false);
    if (restoreFocus) window.requestAnimationFrame(() => actionsTriggerRef.current?.focus());
  }, []);

  const resize = useConversationSidebarResize({
    width,
    onPreviewWidth,
    onWidthChange,
    onResizeStateChange,
    onBeforeStart: () => {
      dismissHoverImmediate();
      closeActions();
    },
  });

  const scheduleHoverOpen = useCallback((
    conversationId: string,
    target: HTMLElement,
    pointerType: string,
  ) => {
    if (
      pointerType === "touch"
      || window.innerWidth <= 680
      || actionsId !== null
      || pendingDelete !== null
      || pendingReset !== null
      || editingId !== null
      || resize.resizing
    ) {
      return;
    }
    clearHoverTimers();
    const fastSweep = !hoverMountedRef.current
      && (pointerSampleRef.current?.speed ?? 0) > HOVER_FAST_VELOCITY_PX_PER_MS;
    const delay = hoverMountedRef.current
      ? HOVER_SWITCH_DELAY_MS
      : fastSweep
        ? HOVER_FAST_SWEEP_DELAY_MS
        : HOVER_OPEN_DELAY_MS;
    hoverOpenTimerRef.current = window.setTimeout(() => {
      hoverOpenTimerRef.current = null;
      if (!target.isConnected) return;
      const rect = target.getBoundingClientRect();
      setHoverAnchor({
        conversationId,
        rect: {
          top: rect.top,
          bottom: rect.bottom,
          left: rect.left,
          right: rect.right,
          height: rect.height,
        },
      });
    }, delay);
  }, [actionsId, clearHoverTimers, editingId, pendingDelete, pendingReset, resize.resizing]);

  useEffect(() => () => clearHoverTimers(), [clearHoverTimers]);

  useEffect(() => {
    if (!hoverAnchor) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") dismissHoverImmediate();
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", dismissHoverImmediate);
    window.addEventListener("resize", dismissHoverImmediate);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", dismissHoverImmediate);
      window.removeEventListener("resize", dismissHoverImmediate);
    };
  }, [dismissHoverImmediate, hoverAnchor]);

  const handleToggle = useCallback(() => {
    if (resize.resizing) resize.finish();
    dismissHoverImmediate();
    closeActions();
    if (!deleting) setPendingDelete(null);
    setPendingReset(null);
    setEditingId(null);
    onToggle();
  }, [closeActions, deleting, dismissHoverImmediate, onToggle, resize]);

  const selectConversation = useCallback((id: string) => {
    dismissHoverImmediate();
    closeActions();
    onSelect(id);
  }, [closeActions, dismissHoverImmediate, onSelect]);

  const openActions = useCallback((
    conversation: ConversationSummary,
    target: HTMLButtonElement,
    clientX: number,
    clientY: number,
  ) => {
    dismissHoverImmediate();
    if (!deleting) setPendingDelete(null);
    setPendingReset(null);
    actionsTriggerRef.current = target;
    setActionsPopoverPosition(conversationActionsPosition(clientX, clientY));
    setChoosingIcon(false);
    setActionsId(conversation.id);
  }, [deleting, dismissHoverImmediate]);

  const commitRename = useCallback((id: string) => {
    onRename(id, editDraftRef.current);
    setEditingId(null);
  }, [onRename]);

  const cancelRename = useCallback(() => {
    setEditingId(null);
  }, []);

  const startRename = (conversation: ConversationSummary) => {
    dismissHoverImmediate();
    setEditDraft(conversation.title);
    setEditingId(conversation.id);
    closeActions();
  };

  const activeHoverAnchor = actionsId === null
    && pendingDelete === null
    && pendingReset === null
    && editingId === null
    && !resize.resizing
    ? hoverAnchor
    : null;
  const hoverPresence = useAnimatedPresence(activeHoverAnchor, HOVER_EXIT_MS);
  hoverMountedRef.current = hoverPresence.mounted;
  const hoveredConversation = useMemo(
    () => (hoverPresence.value
      ? conversations.find((item) => item.id === hoverPresence.value!.conversationId) ?? null
      : null),
    [conversations, hoverPresence.value],
  );
  const hoverPreview = useConversationPreviewCache(hoveredConversation);

  const menuConversation = conversations.find((conversation) => conversation.id === actionsId);
  const actionsPresence = useAnimatedPresence(
    menuConversation && actionsPopoverPosition
      ? { conversation: menuConversation, position: actionsPopoverPosition, choosingIcon }
      : null,
    120,
  );

  const runExport = useCallback(async (id: string, format: ConversationExportFormat) => {
    if (!onExport || exportingId !== null) return;
    closeActions();
    setExportingId(id);
    try {
      await onExport(id, format);
    } finally {
      setExportingId((current) => (current === id ? null : current));
    }
  }, [closeActions, exportingId, onExport]);

  const confirmDelete = async () => {
    if (!pendingDelete || deleting) return;
    setDeleting(true);
    try {
      await onDelete(pendingDelete.id);
    } finally {
      setDeleting(false);
      setPendingDelete(null);
    }
  };

  return (
    <aside
      className={[
        "conversation-sidebar",
        open ? "" : "conversation-sidebar-collapsed",
        resize.resizing ? "conversation-sidebar-resizing" : "",
      ].filter(Boolean).join(" ")}
      aria-label={t("conversations.sidebar")}
      onPointerMove={(event) => {
        const now = performance.now();
        const prev = pointerSampleRef.current;
        if (prev && now > prev.time) {
          const dt = now - prev.time;
          const dist = Math.hypot(event.clientX - prev.x, event.clientY - prev.y);
          pointerSampleRef.current = { x: event.clientX, y: event.clientY, time: now, speed: dist / dt };
        } else {
          pointerSampleRef.current = { x: event.clientX, y: event.clientY, time: now, speed: 0 };
        }
      }}
    >
      {!open ? (
        <CollapsedConversationSidebar
          conversations={sortedConversations}
          activeId={activeId}
          selectedId={selectedId}
          onToggle={handleToggle}
          onNew={onNew}
          onSelect={selectConversation}
          onHoverStart={scheduleHoverOpen}
          onHoverEnd={scheduleHoverClose}
          onScrollDismiss={dismissHoverImmediate}
        />
      ) : <>
      <div
        className="conversation-sidebar-resize-handle"
        role="separator"
        aria-label={t("conversations.sidebar")}
        aria-orientation="vertical"
        aria-valuemin={MIN_CONVERSATION_SIDEBAR_WIDTH}
        aria-valuemax={MAX_CONVERSATION_SIDEBAR_WIDTH}
        aria-valuenow={width}
        aria-valuetext={`${width}px`}
        tabIndex={0}
        onPointerDown={resize.start}
        onPointerMove={resize.resize}
        onPointerUp={resize.stop}
        onPointerCancel={resize.stop}
        onLostPointerCapture={resize.finish}
        onDoubleClick={() => onWidthChange(normalizeConversationSidebarWidth(
          DEFAULT_CONVERSATION_SIDEBAR_WIDTH,
        ))}
        onKeyDown={resize.resizeWithKeyboard}
      />
      <div className="conversation-sidebar-header">
        <span>{t("conversations.title")}</span>
        <button className="sidebar-icon-button" type="button" aria-label={t("conversations.collapseSidebar")} aria-expanded="true" onClick={handleToggle}><PanelLeftClose size={19} /></button>
      </div>
      <button className="new-conversation-button" type="button" onClick={onNew}><Plus size={18} /><span>{t("conversations.create")}</span></button>
      <div className="conversation-sidebar-list-viewport">
        <div
          ref={listRef}
          className="conversation-sidebar-list"
          data-virtualized={virtualList.virtualized ? "true" : undefined}
          onScroll={() => {
            if (hoverMountedRef.current || hoverOpenTimerRef.current !== null) dismissHoverImmediate();
            if (actionsId !== null) closeActions();
            if ((pendingDelete || pendingReset) && !deleting) {
              const trigger = actionsTriggerRef.current;
              const list = listRef.current;
              if (trigger && list) {
                const tr = trigger.getBoundingClientRect();
                const lr = list.getBoundingClientRect();
                if (tr.bottom <= lr.top + 8 || tr.top >= lr.bottom - 8) {
                  setPendingDelete(null);
                  setPendingReset(null);
                }
              }
            }
            listScrollEdges.update();
          }}
        >
          {sortedConversations.length ? virtualList.segments.map((segment) => {
            if (segment.type === "spacer") {
              return (
                <div
                  key={segment.key}
                  data-virtual-spacer="true"
                  aria-hidden="true"
                  style={{ height: segment.height, flexShrink: 0, pointerEvents: "none" }}
                />
              );
            }
            const conversation = sortedConversations[segment.index];
            if (!conversation) return null;
            const isEditing = editingId === conversation.id;
            return (
              <ConversationRow
                key={conversation.id}
                rowRef={virtualList.measureElement}
                dataIndex={segment.index}
                conversation={conversation}
                active={conversation.id === activeId}
                selected={selectedId === conversation.id}
                editing={isEditing}
                editDraft={isEditing ? editDraft : ""}
                actionsOpen={actionsId === conversation.id || pendingDelete?.id === conversation.id || pendingReset?.id === conversation.id}
                onDraftChange={setEditDraft}
                onCommitRename={commitRename}
                onCancelRename={cancelRename}
                onSelect={selectConversation}
                onOpenActions={openActions}
                onHoverStart={scheduleHoverOpen}
                onHoverEnd={scheduleHoverClose}
              />
            );
          }) : (
            <div className="conversation-list-empty">
              <MessageSquare size={15} aria-hidden="true" />
              <span>{t("conversations.empty")}</span>
            </div>
          )}
        </div>
        <SidebarScrollFades containerRef={listFadesRef} top={listScrollEdges.top} bottom={listScrollEdges.bottom} />
      </div>
      {actionsPresence.mounted && actionsPresence.value && (
        <ConversationActionsPopover
          conversation={actionsPresence.value.conversation}
          position={actionsPresence.value.position}
          closing={actionsPresence.closing}
          choosingIcon={actionsPresence.value.choosingIcon}
          exporting={exportingId === actionsPresence.value.conversation.id}
          onChooseIcon={(icon) => {
            onIconChange(actionsPresence.value!.conversation.id, icon);
            closeActions();
          }}
          onStartRename={() => startRename(actionsPresence.value!.conversation)}
          onShowIconPicker={() => setChoosingIcon(true)}
          onExport={onExport ? (format) => {
            void runExport(actionsPresence.value!.conversation.id, format);
          } : undefined}
          onResetCustomization={() => {
            const target = actionsPresence.value!.conversation;
            closeActions();
            setPendingReset(target);
          }}
          titleConfigured={titleConfigured}
          onGenerateTitle={() => {
            void onGenerateTitle(actionsPresence.value!.conversation.id, Boolean(actionsPresence.value!.conversation.summaryTitle));
            closeActions();
          }}
          onOpenTitleSettings={() => {
            closeActions();
            onOpenTitleSettings();
          }}
          onDelete={() => {
            const target = actionsPresence.value!.conversation;
            closeActions();
            setPendingDelete(target);
          }}
          onClose={closeActions}
        />
      )}
      <Popconfirm
        open={Boolean(pendingDelete)}
        anchorRef={actionsTriggerRef}
        placement="right"
        title={t("conversations.delete")}
        message={t("conversations.deleteConfirm", { title: pendingDelete?.title ?? "" })}
        confirmLabel={t("conversations.delete")}
        busy={deleting}
        icon={<Trash2 size={15} />}
        returnFocusRef={actionsTriggerRef}
        onClose={() => setPendingDelete(null)}
        onConfirm={confirmDelete}
      />
      <Popconfirm
        open={Boolean(pendingReset)}
        anchorRef={actionsTriggerRef}
        placement="right"
        title={t("conversations.resetCustomization")}
        message={t("conversations.resetCustomizationConfirm", { title: pendingReset?.title ?? "" })}
        confirmLabel={t("conversations.resetCustomization")}
        tone="primary"
        icon={<RotateCcw size={15} />}
        returnFocusRef={actionsTriggerRef}
        onClose={() => setPendingReset(null)}
        onConfirm={() => {
          if (!pendingReset) return;
          const targetId = pendingReset.id;
          setPendingReset(null);
          onResetCustomization(targetId);
        }}
      />
      </>}
      {hoverPresence.mounted && hoverPresence.value && hoveredConversation && (
        <ConversationHoverCard
          conversation={hoveredConversation}
          anchorRect={hoverPresence.value.rect}
          preview={hoverPreview.preview}
          loading={hoverPreview.loading}
          error={hoverPreview.error}
          closing={hoverPresence.closing}
          titleConfigured={titleConfigured}
          onPointerEnter={cancelHoverClose}
          onPointerLeave={scheduleHoverClose}
          onSelectPlayer={(conversationId, speakerId) => {
            dismissHoverImmediate();
            onSelectPlayer(conversationId, speakerId);
          }}
          onGenerateSummary={onGenerateSummary}
          onOpenTitleSettings={() => {
            dismissHoverImmediate();
            onOpenTitleSettings();
          }}
        />
      )}
    </aside>
  );
});

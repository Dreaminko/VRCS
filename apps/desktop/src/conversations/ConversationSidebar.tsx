import { memo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { MessageSquare, PanelLeftClose, Plus, Search, Trash2, X } from "lucide-react";
import type { RefObject } from "react";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { ConfirmDialog } from "../app/components/ConfirmDialog";
import type { ConversationIcon, ConversationSummary } from "./conversations";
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
import { ConversationRow } from "./ConversationSidebarItems";
import { useConversationSidebarResize } from "./useConversationSidebarResize";
import type { SubtitleSearchHit } from "../subtitles/types";
import { ConversationSearchResults } from "./ConversationSearchResults";

type SidebarProps = {
  open: boolean;
  conversations: ConversationSummary[];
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
  onGenerateTitle: (id: string, regenerate: boolean) => Promise<void>;
  titleConfigured: boolean;
  onOpenTitleSettings: () => void;
  onSelectAt: (conversationId: string, subtitleId: number) => void;
  onFocusSearch: () => void;
  search: {
    query: string;
    setQuery: (query: string) => void;
    items: SubtitleSearchHit[];
    loading: boolean;
    loadingMore: boolean;
    hasMore: boolean;
    failed: boolean;
    searchable: boolean;
    active: boolean;
    clear: () => void;
    loadMore: () => Promise<void>;
    inputRef: RefObject<HTMLInputElement | null>;
  };
};


export const ConversationSidebar = memo(function ConversationSidebar({
  open,
  conversations,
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
  onGenerateTitle,
  titleConfigured,
  onOpenTitleSettings,
  onSelectAt,
  onFocusSearch,
  search,
}: SidebarProps) {
  const { t } = useTranslation();
  const active = conversations.find((conversation) => conversation.id === activeId);
  const history = conversations.filter((conversation) => conversation.id !== activeId);
  const [actionsId, setActionsId] = useState<string | null>(null);
  const [actionsPopoverPosition, setActionsPopoverPosition] = useState<ConversationActionsPosition | null>(null);
  const [choosingIcon, setChoosingIcon] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [pendingDelete, setPendingDelete] = useState<ConversationSummary | null>(null);
  const [deleting, setDeleting] = useState(false);
  const actionsTriggerRef = useRef<HTMLButtonElement>(null);

  const closeActions = (restoreFocus = false) => {
    setActionsId(null);
    setChoosingIcon(false);
    if (restoreFocus) window.requestAnimationFrame(() => actionsTriggerRef.current?.focus());
  };

  const resize = useConversationSidebarResize({
    width,
    onPreviewWidth,
    onWidthChange,
    onResizeStateChange,
    onBeforeStart: () => closeActions(),
  });

  const handleToggle = () => {
    if (resize.resizing) resize.finish();
    closeActions();
    setEditingId(null);
    onToggle();
  };

  const selectConversation = (id: string) => {
    closeActions();
    onSelect(id);
  };

  const openActions = (
    conversation: ConversationSummary,
    target: HTMLButtonElement,
    clientX: number,
    clientY: number,
  ) => {
    actionsTriggerRef.current = target;
    setActionsPopoverPosition(conversationActionsPosition(clientX, clientY));
    setChoosingIcon(false);
    setActionsId(conversation.id);
  };

  const startRename = (conversation: ConversationSummary) => {
    setEditDraft(conversation.title);
    setEditingId(conversation.id);
    closeActions();
  };

  const menuConversation = conversations.find((conversation) => conversation.id === actionsId);
  const actionsPresence = useAnimatedPresence(
    menuConversation && actionsPopoverPosition
      ? { conversation: menuConversation, position: actionsPopoverPosition, choosingIcon }
      : null,
    120,
  );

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
    >
      {!open ? (
        <CollapsedConversationSidebar
          conversations={conversations}
          activeId={activeId}
          selectedId={selectedId}
          onToggle={handleToggle}
          onNew={onNew}
          onSelect={onSelect}
          onSearch={onFocusSearch}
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
      <div className="conversation-search-field">
        <Search size={15} aria-hidden="true" />
        <input
          ref={search.inputRef}
          type="search"
          value={search.query}
          aria-label={t("conversations.search")}
          placeholder={t("conversations.searchPlaceholder")}
          onChange={(event) => search.setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.preventDefault();
            search.clear();
          }}
        />
        {search.active && (
          <button type="button" aria-label={t("conversations.clearSearch")} onClick={search.clear}>
            <X size={14} />
          </button>
        )}
      </div>
      <div className={`conversation-sidebar-list ${search.active ? "search-active" : ""}`} onScroll={() => closeActions()}>
        {search.active ? (
          <ConversationSearchResults
            query={search.query}
            items={search.items}
            conversations={conversations}
            loading={search.loading}
            loadingMore={search.loadingMore}
            hasMore={search.hasMore}
            failed={search.failed}
            searchable={search.searchable}
            onLoadMore={search.loadMore}
            onSelect={onSelectAt}
            onSelectConversation={selectConversation}
          />
        ) : <>
        {active && (
          <section className="conversation-group" aria-labelledby="current-conversation-heading">
            <h2 id="current-conversation-heading">{t("conversations.current")}</h2>
            <ConversationRow
              conversation={active}
              active
              selected={selectedId === active.id}
              editing={editingId === active.id}
              editDraft={editDraft}
              actionsOpen={actionsId === active.id}
              onDraftChange={setEditDraft}
              onCommitRename={() => {
                onRename(active.id, editDraft);
                setEditingId(null);
              }}
              onCancelRename={() => setEditingId(null)}
              onSelect={selectConversation}
              onOpenActions={openActions}
            />
          </section>
        )}
        <section className="conversation-group" aria-labelledby="recent-conversations-heading">
          <h2 id="recent-conversations-heading">{t("conversations.previous")}</h2>
          {history.length ? history.map((conversation) => (
            <ConversationRow
              key={conversation.id}
              conversation={conversation}
              selected={selectedId === conversation.id}
              editing={editingId === conversation.id}
              editDraft={editDraft}
              actionsOpen={actionsId === conversation.id}
              onDraftChange={setEditDraft}
              onCommitRename={() => {
                onRename(conversation.id, editDraft);
                setEditingId(null);
              }}
              onCancelRename={() => setEditingId(null)}
              onSelect={selectConversation}
              onOpenActions={openActions}
            />
          )) : <div className="conversation-list-empty">
            <MessageSquare size={15} aria-hidden="true" />
            <span>{t("conversations.empty")}</span>
          </div>}
        </section>
        </>}
      </div>
      {actionsPresence.mounted && actionsPresence.value && (
        <ConversationActionsPopover
          conversation={actionsPresence.value.conversation}
          position={actionsPresence.value.position}
          closing={actionsPresence.closing}
          choosingIcon={actionsPresence.value.choosingIcon}
          onChooseIcon={(icon) => {
            onIconChange(actionsPresence.value!.conversation.id, icon);
            closeActions();
          }}
          onStartRename={() => startRename(actionsPresence.value!.conversation)}
          onShowIconPicker={() => setChoosingIcon(true)}
          onResetCustomization={() => {
            onResetCustomization(actionsPresence.value!.conversation.id);
            closeActions();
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
      <ConfirmDialog
        open={Boolean(pendingDelete)}
        title={t("conversations.delete")}
        message={t("conversations.deleteConfirm", { title: pendingDelete?.title ?? "" })}
        confirmLabel={t("conversations.delete")}
        busy={deleting}
        icon={<Trash2 size={16} />}
        returnFocusRef={actionsTriggerRef}
        onClose={() => setPendingDelete(null)}
        onConfirm={confirmDelete}
      />
      </>}
    </aside>
  );
});

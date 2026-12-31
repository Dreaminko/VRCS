import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { BookOpenText, RefreshCw, Search, Settings, X } from "lucide-react";

import { timestamp } from "../../shared/app-utils";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { useTimeFormat } from "../../shared/useTimeFormat";
import { useVirtualList } from "../../shared/hooks/use-virtual-list";
import { DropdownField } from "../../shared/ui/DropdownField";
import { EmptyState } from "../../shared/ui/EmptyState";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import { getLearningItemEdits } from "../learning-store-core";
import type { LearningItemKind, LearningItemSummary } from "../types";
import { LearningItemDetail } from "./LearningItemDetail";
import { LearningSettingsDialog } from "./LearningSettingsDialog";

const ESTIMATED_INBOX_ROW_HEIGHT = 76;
const estimateInboxRowHeight = () => ESTIMATED_INBOX_ROW_HEIGHT;

export function LearningInbox({
  workspace,
  ankiEnabled,
  ankiAvailable,
  onOpenAiSettings,
  detailOpen,
  onDetailOpen,
  visible,
  onOpenMaterials,
}: {
  workspace: LearningWorkspaceController;
  ankiEnabled: boolean;
  ankiAvailable: boolean;
  onOpenAiSettings: () => void;
  detailOpen: boolean;
  onDetailOpen: (open: boolean) => void;
  visible: boolean;
  onOpenMaterials: () => void;
}) {
  const { t } = useTranslation();
  const [localQuery, setLocalQuery] = useState("");
  const [localKindFilter, setLocalKindFilter] = useState<LearningItemKind | "all">("all");
  const query = workspace.searchQuery ?? localQuery;
  const setQuery = workspace.setSearchQuery ?? setLocalQuery;
  const kindFilter = workspace.kindFilter ?? localKindFilter;
  const setKindFilter = workspace.setKindFilter ?? setLocalKindFilter;
  const [view, setView] = useState<"study" | "card">("study");
  const [settingsMode, setSettingsMode] = useState<"preferences" | "templates" | null>(null);
  const [settingsTemplateKey, setSettingsTemplateKey] = useState<string | undefined>(undefined);
  const settingsButtonRef = useRef<HTMLButtonElement>(null);
  const detailPaneRef = useRef<HTMLElement>(null);
  const detailScrollRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const pendingFocusRef = useRef<{ id: number; preventScroll?: boolean } | null>(null);
  const scrollPositions = useRef<Record<string, number>>({});
  const revealedSelectionIdRef = useRef<number | null>(null);
  const itemsRef = useRef(workspace.items);
  itemsRef.current = workspace.items;
  const serverBackedSearch = workspace.searchQuery !== undefined;
  const filteredItems = useMemo(
    () => filterLearningItems(workspace.items, serverBackedSearch ? "" : query, kindFilter),
    [kindFilter, query, serverBackedSearch, workspace.items],
  );
  const kindFilterOptions = useMemo(() => kindOptions(t), [t]);
  const statusFilterOptions = useMemo(() => statusOptions(t), [t]);
  const getScrollElement = useCallback(() => listRef.current, []);
  const getItemKey = useCallback(
    (index: number) => filteredItems[index]?.id ?? index,
    [filteredItems],
  );
  const virtualWindow = useVirtualList({
    count: filteredItems.length,
    getScrollElement,
    estimateSize: estimateInboxRowHeight,
    getItemKey,
    disabled: workspace.loading,
    initialViewportHeight: 640,
  });
  const syncListScroll = virtualWindow.syncScroll;
  const filterResetKey = `${query}\0${kindFilter}\0${workspace.statusFilter}`;
  const prevFilterResetKeyRef = useRef(filterResetKey);
  useLayoutEffect(() => {
    if (prevFilterResetKeyRef.current === filterResetKey) return;
    prevFilterResetKeyRef.current = filterResetKey;
    const list = listRef.current;
    if (list) {
      list.scrollTop = 0;
    }
    syncListScroll(0);
  }, [filterResetKey, syncListScroll]);
  const selectedSummary = workspace.selectedId !== null
    ? filteredItems.find((candidate) => candidate.id === workspace.selectedId) ?? null
    : filteredItems[0] ?? null;
  const activeId = selectedSummary?.id ?? workspace.selectedId;
  const item = activeId !== null && workspace.selectedItem?.id === activeId
    ? workspace.selectedItem
    : null;
  const scrollKey = `${activeId}:${view}`;

  const updateFilters = useCallback((nextQuery: string, nextKindFilter: LearningItemKind | "all") => {
    setQuery(nextQuery);
    setKindFilter(nextKindFilter);
    if (workspace.selectedId === null) return;
    const nextFiltered = filterLearningItems(
      workspace.items,
      serverBackedSearch ? "" : nextQuery,
      nextKindFilter,
    );
    if (!nextFiltered.some((candidate) => candidate.id === workspace.selectedId) && nextFiltered[0]) {
      revealedSelectionIdRef.current = nextFiltered[0].id;
      workspace.setSelectedId(nextFiltered[0].id);
    }
  }, [serverBackedSearch, setKindFilter, setQuery, workspace.items, workspace.selectedId, workspace.setSelectedId]);

  const hasActiveFilters = query.trim().length > 0 || kindFilter !== "all" || workspace.statusFilter !== "all";
  const clearFilters = useCallback(() => {
    updateFilters("", "all");
    if (workspace.statusFilter !== "all") {
      workspace.setStatusFilter("all");
    }
  }, [updateFilters, workspace.setStatusFilter, workspace.statusFilter]);

  // Reveal items opened from another page once items finish loading.
  useEffect(() => {
    const selectedId = workspace.selectedId;
    if (selectedId === null) {
      revealedSelectionIdRef.current = null;
      return;
    }
    if (revealedSelectionIdRef.current === selectedId) return;
    if (!workspace.items.some((candidate) => candidate.id === selectedId)) return;
    revealedSelectionIdRef.current = selectedId;
    if (!filteredItems.some((candidate) => candidate.id === selectedId)) {
      setQuery("");
      setKindFilter("all");
    }
  }, [filteredItems, setKindFilter, setQuery, workspace.items, workspace.selectedId]);

  useLayoutEffect(() => {
    if (visible && detailScrollRef.current) {
      detailScrollRef.current.scrollTop = scrollPositions.current[scrollKey] ?? 0;
    }
  }, [scrollKey, visible, detailOpen]);

  const handleSelectItem = useCallback((id: number) => {
    const nextItem = itemsRef.current.find((candidate) => candidate.id === id);
    if (!nextItem?.has_draft && !getLearningItemEdits(id)?.draft) {
      setView("study");
    }
    workspace.setSelectedId(id);
    onDetailOpen(true);
    requestAnimationFrame(() => {
      if (!listRef.current?.offsetParent) detailPaneRef.current?.focus({ preventScroll: true });
    });
  }, [onDetailOpen, workspace.setSelectedId]);

  useLayoutEffect(() => {
    const pending = pendingFocusRef.current;
    if (!pending) return;
    const target = listRef.current?.querySelector<HTMLButtonElement>(
      `.learning-item-row[data-item-id="${pending.id}"]`,
    );
    if (!target || target.offsetParent === null) return;
    pendingFocusRef.current = null;
    target.focus(pending.preventScroll ? { preventScroll: true } : undefined);
  });

  const returnToList = () => {
    onDetailOpen(false);
    requestAnimationFrame(() => {
      const list = listRef.current;
      if (!list || activeId === null) return;
      const activeIndex = filteredItems.findIndex((candidate) => candidate.id === activeId);
      if (activeIndex < 0) return;
      virtualWindow.scrollToIndex(activeIndex, {
        block: "center",
        onSettled: () => {
          const target = listRef.current?.querySelector<HTMLButtonElement>(
            `.learning-item-row[data-item-id="${activeId}"]`,
          );
          if (target && target.offsetParent !== null) {
            pendingFocusRef.current = null;
            target.focus({ preventScroll: true });
          } else {
            pendingFocusRef.current = { id: activeId, preventScroll: true };
          }
        },
      });
    });
  };

  return (
    <div className="learning-inbox" data-detail-open={detailOpen && activeId !== null}>
      <aside className="learning-item-pane" aria-label={t("learning.inbox.title")}>
        <div className="learning-pane-toolbar">
          <div className="learning-pane-toolbar-top learning-pane-header">
            <div className="learning-pane-title">
              <h2>{t("learning.inbox.title")}</h2>
              <span className="learning-inbox-count">{t("learning.inbox.count", { count: filteredItems.length })}</span>
            </div>
            <div className="learning-pane-actions">
              <button
                className="secondary-button learning-material-trigger"
                type="button"
                onClick={onOpenMaterials}
              >
                <BookOpenText size={14} aria-hidden="true" />
                <span>{t("learning.materials.title")}</span>
              </button>
              <button
                ref={settingsButtonRef}
                className="dock-button learning-material-entry"
                type="button"
                aria-label={t("learning.settings.title")}
                data-tooltip={t("learning.settings.title")}
                onClick={() => {
                  setSettingsTemplateKey(undefined);
                  setSettingsMode("preferences");
                }}
              >
                <Settings size={16} />
              </button>
            </div>
          </div>
          <div className="learning-pane-filters">
            <div className="learning-pane-search-row">
              <div className="learning-material-search">
                <Search size={15} />
                <input
                  value={query}
                  type="search"
                  placeholder={t("learning.materials.searchPlaceholder")}
                  aria-label={t("learning.inbox.search")}
                  onChange={(event) => updateFilters(event.target.value, kindFilter)}
                  onKeyDown={(event) => {
                    if (isImeComposingEvent(event)) return;
                    if (event.key !== "Escape" || !query) return;
                    event.preventDefault();
                    updateFilters("", kindFilter);
                  }}
                />
                {query && (
                  <button
                    className="learning-search-clear"
                    type="button"
                    aria-label={t("conversations.clearSearch")}
                    onClick={() => updateFilters("", kindFilter)}
                  >
                    <X size={14} />
                  </button>
                )}
              </div>
              <DropdownField
                compact
                floating
                label={t("learning.inbox.kindFilter")}
                value={kindFilter}
                options={kindFilterOptions}
                onChange={(value) => updateFilters(query, value as LearningItemKind | "all")}
              />
            </div>
            <div className="learning-status-pills" role="group" aria-label={t("learning.inbox.statusFilter")}>
              {statusFilterOptions.map((option) => (
                <button
                  key={option.value}
                  type="button"
                  className={workspace.statusFilter === option.value ? "active" : ""}
                  aria-pressed={workspace.statusFilter === option.value}
                  onClick={() => workspace.setStatusFilter(option.value as typeof workspace.statusFilter)}
                >
                  {option.label}
                </button>
              ))}
            </div>
          </div>
        </div>
        {workspace.error && (
          <InlineAlert
            tone="error"
            compact
            className="learning-error"
            onClose={workspace.clearError}
            closeLabel={t("common.close")}
          >
            {workspace.error}
          </InlineAlert>
        )}
        <div
          className="learning-item-list"
          ref={listRef}
          onKeyDown={(event) => {
            if ((event.key !== "ArrowDown" && event.key !== "ArrowUp") || !filteredItems.length) return;
            event.preventDefault();
            const currentIndex = filteredItems.findIndex((candidate) => candidate.id === activeId);
            const delta = event.key === "ArrowDown" ? 1 : -1;
            const nextIndex = currentIndex < 0
              ? 0
              : Math.max(0, Math.min(filteredItems.length - 1, currentIndex + delta));
            const nextItem = filteredItems[nextIndex];
            if (!nextItem) return;
            workspace.setSelectedId(nextItem.id);
            const existing = listRef.current?.querySelector<HTMLButtonElement>(
              `.learning-item-row[data-item-id="${nextItem.id}"]`,
            );
            virtualWindow.scrollToIndex(nextIndex, { block: "nearest" });
            if (existing) {
              pendingFocusRef.current = null;
              existing.focus();
            } else {
              pendingFocusRef.current = { id: nextItem.id };
            }
          }}
        >
          {workspace.loading ? (
            <EmptyState
              surface="learning"
              variant="loading"
              icon={<RefreshCw className="learning-spin" size={20} />}
              message={t("common.loading")}
            />
          ) : filteredItems.length ? (
            virtualWindow.segments.map((segment) => {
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
              const candidate = filteredItems[segment.index];
              if (!candidate) return null;
              return (
                <LearningItemRow
                  key={candidate.id}
                  rowRef={virtualWindow.measureElement}
                  dataIndex={segment.index}
                  item={candidate}
                  active={candidate.id === activeId}
                  locale={workspace.locale}
                  onSelect={handleSelectItem}
                />
              );
            })
          ) : hasActiveFilters ? (
            <EmptyState
              surface="learning"
              variant="filtered"
              message={t("learning.inbox.filteredEmpty")}
              secondaryAction={{
                label: t("common.clearFilters"),
                onClick: clearFilters,
              }}
            />
          ) : (
            <EmptyState
              surface="learning"
              variant="empty"
              icon={<BookOpenText size={22} />}
              message={t("learning.inbox.emptyNoItems")}
              primaryAction={{
                label: t("learning.materials.title"),
                icon: <BookOpenText size={14} aria-hidden="true" />,
                onClick: onOpenMaterials,
              }}
            />
          )}
          {!workspace.loading && workspace.hasMore && (
            <footer className="learning-inbox-pagination">
              <button className="secondary-button" type="button" aria-busy={workspace.loadingMore || undefined} disabled={workspace.loadingMore} onClick={() => void workspace.loadMore()}>
                {t(workspace.loadingMore ? "learning.inbox.loadingMore" : "learning.inbox.loadMore")}
              </button>
            </footer>
          )}
        </div>
      </aside>
      <section
        className="learning-detail-pane"
        ref={detailPaneRef}
        tabIndex={-1}
        aria-label={t("learning.detail.views")}
      >
        {item ? (
          <LearningItemDetail
            key={item.id}
            item={item}
            workspace={workspace}
            ankiEnabled={ankiEnabled}
            ankiAvailable={ankiAvailable}
            onOpenAiSettings={onOpenAiSettings}
            onOpenCardTemplates={(templateKey) => {
              setSettingsTemplateKey(templateKey);
              setSettingsMode("templates");
            }}
            view={view}
            onViewChange={setView}
            onBack={returnToList}
            scrollRef={detailScrollRef}
            onScroll={(event) => {
              if (event.currentTarget.offsetParent) scrollPositions.current[scrollKey] = event.currentTarget.scrollTop;
            }}
          />
        ) : activeId !== null ? (
          workspace.detailError ? (
            <div className="learning-empty" role="alert">
              <p>{workspace.detailError}</p>
              <button
                className="secondary-button"
                type="button"
                onClick={() => workspace.retrySelectedItem()}
              >
                {t("common.retry")}
              </button>
            </div>
          ) : (
            <div className="learning-empty" role="status">
              <RefreshCw className="learning-spin" size={20} />
              <p>{t("common.loading")}</p>
            </div>
          )
        ) : (
          <div className="learning-empty"><BookOpenText size={22} /><p>{t("learning.inbox.selectHint")}</p></div>
        )}
      </section>
      <LearningSettingsDialog
        open={settingsMode !== null}
        mode={settingsMode ?? "preferences"}
        initialTemplateKey={settingsTemplateKey}
        returnFocusRef={settingsButtonRef}
        onClose={() => setSettingsMode(null)}
      />
    </div>
  );
}

const LearningItemRow = memo(function LearningItemRow({
  rowRef,
  dataIndex,
  item,
  active,
  locale,
  onSelect,
}: {
  rowRef?: (node: HTMLElement | null) => void;
  dataIndex?: number;
  item: LearningItemSummary;
  active: boolean;
  locale: string;
  onSelect: (id: number) => void;
}) {
  const { t } = useTranslation();
  const { timeFormatPreference } = useTimeFormat();
  const title = item.selected_text || item.working_text.split(/\r?\n/, 1)[0]?.trim();
  const context = item.selected_text ? item.working_text : item.working_text.slice(title?.length ?? 0).trim();
  const preview = item.source_translation || context;
  return (
    <button
      ref={rowRef}
      data-index={dataIndex}
      className={`learning-item-row ${active ? "active" : ""}`}
      type="button"
      data-item-id={item.id}
      aria-current={active ? "true" : undefined}
      onClick={() => onSelect(item.id)}
    >
      <strong>{title}</strong>
      {preview && preview !== title && <p>{preview}</p>}
      <span className="learning-item-row-meta">
        <span>{t(`learning.kinds.${item.kind}`)}</span>
        <span className={`learning-status learning-status-${item.status}`}>{t(`learning.statuses.${item.status}`)}</span>
        <time>{timestamp(item.updated_at, locale, timeFormatPreference)}</time>
      </span>
    </button>
  );
});

function filterLearningItems(
  items: readonly LearningItemSummary[],
  query: string,
  kindFilter: LearningItemKind | "all",
): LearningItemSummary[] {
  const normalizedQuery = query.trim().toLocaleLowerCase();
  return items.filter((candidate) => {
    if (kindFilter !== "all" && candidate.kind !== kindFilter) return false;
    if (normalizedQuery) {
      const searchable = [
        candidate.selected_text,
        candidate.working_text,
        candidate.source_text,
        candidate.source_translation,
        candidate.analysis_summary,
      ].filter(Boolean).join("\n").toLocaleLowerCase();
      if (!searchable.includes(normalizedQuery)) return false;
    }
    return true;
  });
}

function statusOptions(t: (key: string) => string) {
  return [
    { value: "all", label: t("learning.filters.all") },
    { value: "collected", label: t("learning.filters.collected") },
    { value: "analyzed", label: t("learning.filters.analyzed") },
    { value: "card_draft", label: t("learning.filters.cardDraft") },
    { value: "exported", label: t("learning.filters.exported") },
    { value: "archived", label: t("learning.filters.archived") },
  ];
}

function kindOptions(t: (key: string) => string) {
  return [
    { value: "all", label: t("learning.filters.all") },
    { value: "word", label: t("learning.kinds.word") },
    { value: "sentence", label: t("learning.kinds.sentence") },
    { value: "excerpt", label: t("learning.kinds.excerpt") },
  ];
}

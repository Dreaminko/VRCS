import { memo, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import {
  AudioLines,
  BookOpen,
  BookOpenText,
  Bot,
  Check,
  Copy,
  GraduationCap,
  Info,
  KeyRound,
  Languages,
  Layers3,
  Link,
  LoaderCircle,
  MessageSquare,
  MessageSquarePlus,
  Plus,
  ScanEye,
  Search,
  SearchX,
  Send,
  Settings as SettingsIcon,
  Shrink,
  SlidersHorizontal,
  Subtitles,
  Volume2,
  type LucideIcon,
} from "lucide-react";

import { conversationTime, localizedError, timestamp } from "../shared/app-utils";
import { contentLanguageTag } from "../shared/ui-language";
import type { useTimeFormat } from "../shared/useTimeFormat";
import type { ConversationSummary } from "../conversations/conversations";
import type { DictionaryEntry } from "../dictionary/types";
import type { LearningItemSummary } from "../learning/types";
import type { SettingsCategory } from "../settings/settings-types";
import { InlineAlert } from "../shared/ui/InlineAlert";
import type { SubtitleSearchHit } from "../subtitles/types";
import { HighlightedSnippet, HighlightedText } from "./GlobalSearchHighlight";
import { dictEntryKey } from "./useGlobalSearchNavigation";
import type {
  GlobalSearchAsyncDomain,
  GlobalSearchTab,
  QuickActionId,
  QuickActionItem,
  SettingsSearchTarget,
} from "./types";

export const SETTINGS_CATEGORY_ICONS: Record<SettingsCategory, LucideIcon> = {
  system: SlidersHorizontal,
  audio: Volume2,
  recognition: AudioLines,
  translation: Languages,
  vr_overlay: Layers3,
  vision: ScanEye,
  ocr: ScanEye,
  glossary: BookOpenText,
  api: KeyRound,
  learning: GraduationCap,
  connections: Link,
  about: Info,
  debug: SettingsIcon,
};

const QUICK_ACTION_ICONS: Record<QuickActionId, LucideIcon> = {
  newConversation: MessageSquarePlus,
  toggleChatbox: Send,
  enterCompact: Shrink,
};

export type GlobalSearchResultsViewContext = {
  tab: GlobalSearchTab;
  showAll: boolean;
  hasTabSearchInput: boolean;
  trimmedQuery: string;
  locale: string;
  timeFormatPreference: ReturnType<typeof useTimeFormat>["timeFormatPreference"];
  conversationMap: ReadonlyMap<string, ConversationSummary>;
  activeActionId: string | null;
  hasAnyAsyncPending: boolean;
  hasAnyResults: boolean;
  aiShortcutLabel?: string;
  aiActive?: boolean;
};

export type GlobalSearchResultsVisibility = {
  subtitles: boolean;
  conversations: boolean;
  learning: boolean;
  dictionary: boolean;
  settings: boolean;
};

export type GlobalSearchAsyncDomainView<TItem> = {
  visibleItems: TItem[];
  totalCount: number;
  pending: boolean;
  loading: boolean;
  failed: boolean;
};

export type GlobalSearchSubtitleDomainView = GlobalSearchAsyncDomainView<SubtitleSearchHit> & {
  hasMore: boolean;
  loadingMore: boolean;
  loadMoreFailed: boolean;
};

export type GlobalSearchResultsDomains = {
  subtitles: GlobalSearchSubtitleDomainView;
  conversations: {
    visibleItems: ConversationSummary[];
    totalCount: number;
  };
  learning: GlobalSearchAsyncDomainView<LearningItemSummary>;
  dictionary: GlobalSearchAsyncDomainView<DictionaryEntry>;
  settings: {
    visibleItems: SettingsSearchTarget[];
    quickActions: QuickActionItem[];
  };
};

export type GlobalSearchDictionaryUiState = {
  expandedKey: string | null;
  setExpandedKey: Dispatch<SetStateAction<string | null>>;
};

export type GlobalSearchResultsActions = {
  onSelectTab: (tab: GlobalSearchTab) => void;
  onRetryDomain: (domain: GlobalSearchAsyncDomain) => void;
  onLoadMoreSubtitles: () => Promise<void>;
  onActivateSubtitle: (hit: SubtitleSearchHit) => void;
  onActivateConversation: (conversation: Pick<ConversationSummary, "id" | "title">) => void;
  onActivateLearning: (item: LearningItemSummary) => void;
  onActivateSetting: (setting: SettingsSearchTarget) => void;
  onActivateQuickAction: (actionId: QuickActionId) => void;
  onCollectDictionaryEntry?: (entry: DictionaryEntry) => Promise<void>;
  onAskAi?: () => void;
};

export type GlobalSearchResultsProps = {
  viewContext: GlobalSearchResultsViewContext;
  visibility: GlobalSearchResultsVisibility;
  domains: GlobalSearchResultsDomains;
  dictionaryUi: GlobalSearchDictionaryUiState;
  actions: GlobalSearchResultsActions;
};

export function GlobalSearchResults({
  viewContext,
  visibility,
  domains,
  dictionaryUi,
  actions,
}: GlobalSearchResultsProps) {
  const {
    tab,
    showAll,
    hasTabSearchInput,
    trimmedQuery,
    locale,
    timeFormatPreference,
    conversationMap,
    activeActionId,
    hasAnyAsyncPending,
    hasAnyResults,
    aiShortcutLabel,
    aiActive,
  } = viewContext;
  const {
    subtitles: showSubtitles,
    conversations: showConversations,
    learning: showLearning,
    dictionary: showDictionary,
    settings: showSettings,
  } = visibility;
  const {
    failed: subtitleFailed,
    loadMoreFailed: subtitleLoadMoreFailed,
    pending: subtitlePending,
    loading: subtitleLoading,
    loadingMore: subtitleLoadingMore,
    hasMore: subtitleHasMore,
    totalCount: totalSubtitleCount,
    visibleItems: visibleSubtitles,
  } = domains.subtitles;
  const {
    totalCount: totalConversationCount,
    visibleItems: visibleConversations,
  } = domains.conversations;
  const {
    failed: learningFailed,
    pending: learningPending,
    loading: learningLoading,
    totalCount: totalLearningCount,
    visibleItems: visibleLearning,
  } = domains.learning;
  const {
    failed: dictionaryFailed,
    pending: dictionaryPending,
    loading: dictionaryLoading,
    totalCount: totalDictionaryCount,
    visibleItems: visibleDictionary,
  } = domains.dictionary;
  const {
    visibleItems: visibleSettings,
    quickActions: visibleQuickActions,
  } = domains.settings;
  const {
    expandedKey: expandedDictKey,
    setExpandedKey: setExpandedDictKey,
  } = dictionaryUi;
  const {
    onSelectTab,
    onRetryDomain,
    onLoadMoreSubtitles,
    onActivateSubtitle,
    onActivateConversation,
    onActivateLearning,
    onActivateSetting,
    onActivateQuickAction,
    onCollectDictionaryEntry,
  } = actions;
  const { t } = useTranslation();
  const [copiedDictKey, setCopiedDictKey] = useState<string | null>(null);
  const [dictCopyErrors, setDictCopyErrors] = useState<Record<string, string>>({});
  const [addedDictKeys, setAddedDictKeys] = useState<Record<string, boolean>>({});
  const [addingDictKey, setAddingDictKey] = useState<string | null>(null);
  const [dictCollectErrors, setDictCollectErrors] = useState<Record<string, string>>({});
  const copiedTimerRef = useRef<number | null>(null);
  const copyRequestIdRef = useRef(0);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
        copiedTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    setDictCollectErrors({});
    setDictCopyErrors({});
    setCopiedDictKey(null);
    if (copiedTimerRef.current !== null) {
      window.clearTimeout(copiedTimerRef.current);
      copiedTimerRef.current = null;
    }
  }, [trimmedQuery]);

  const handleCopyDictionaryEntry = async (key: string, entry: DictionaryEntry) => {
    const requestId = ++copyRequestIdRef.current;
    if (copiedTimerRef.current !== null) {
      window.clearTimeout(copiedTimerRef.current);
      copiedTimerRef.current = null;
    }
    setDictCopyErrors((prev) => {
      if (!(key in prev)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });

    const writeText = navigator.clipboard?.writeText?.bind(navigator.clipboard);
    if (!writeText) {
      setCopiedDictKey((c) => (c === key ? null : c));
      setDictCopyErrors((prev) => ({
        ...prev,
        [key]: t("globalSearch.errors.copyFailed"),
      }));
      return;
    }

    try {
      await writeText(`${entry.term}: ${entry.definition}`);
      if (!mountedRef.current || copyRequestIdRef.current !== requestId) return;
      setCopiedDictKey(key);
      copiedTimerRef.current = window.setTimeout(() => {
        copiedTimerRef.current = null;
        setCopiedDictKey((c) => (c === key ? null : c));
      }, 1400);
    } catch {
      if (!mountedRef.current || copyRequestIdRef.current !== requestId) return;
      setCopiedDictKey((c) => (c === key ? null : c));
      setDictCopyErrors((prev) => ({
        ...prev,
        [key]: t("globalSearch.errors.copyFailed"),
      }));
    }
  };

  const hasVisibleAsyncFailure = (showSubtitles && subtitleFailed)
    || (showLearning && learningFailed)
    || (showDictionary && dictionaryFailed);

  return (
    <>
      {showSubtitles && subtitleFailed && (
        <InlineAlert
          tone="error"
          compact
          className="global-search-alert"
          actionLabel={t("globalSearch.retry")}
          onAction={() => onRetryDomain("subtitles")}
        >
          {t("conversations.searchFailed")}
        </InlineAlert>
      )}

      {showSubtitles && !subtitleFailed && (visibleSubtitles.length > 0 || (tab === "subtitles" && (subtitlePending || subtitleLoading))) && (
        <section className="global-search-section global-search-results-section">
          <div className="global-search-section-header">
            <span>
              <Subtitles size={13} aria-hidden="true" />
              {t("globalSearch.tabs.subtitles")}
              {subtitleLoading && visibleSubtitles.length > 0 && (
                <LoaderCircle className="spinning global-search-section-spinner" size={12} aria-hidden="true" />
              )}
            </span>
            {showAll && (totalSubtitleCount > visibleSubtitles.length || subtitleHasMore) && (
              <button type="button" onClick={() => onSelectTab("subtitles")}>
                {subtitleHasMore
                  ? t("globalSearch.viewAll")
                  : t("globalSearch.viewAllCount", { count: totalSubtitleCount })}
              </button>
            )}
          </div>
          {visibleSubtitles.length > 0 ? (
            <div className={`global-search-section-items${subtitleLoading ? " is-refreshing" : ""}`}>
              {visibleSubtitles.map((hit) => (
                <SubtitleResultRow
                  key={`${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? hit.subtitle.created_at}`}
                  hit={hit}
                  query={trimmedQuery}
                  conversationTitle={hit.subtitle.conversation_id ? conversationMap.get(hit.subtitle.conversation_id)?.title : undefined}
                  locale={locale}
                  timeFormatPreference={timeFormatPreference}
                  active={activeActionId === `sub:${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? ""}`}
                  onSelect={onActivateSubtitle}
                />
              ))}
            </div>
          ) : (
            <p className="global-search-status" role="status">
              <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
            </p>
          )}
          {tab === "subtitles" && subtitleHasMore && !subtitleFailed && !subtitleLoading && !subtitlePending && (
            subtitleLoadMoreFailed ? (
              <InlineAlert
                tone="error"
                compact
                className="global-search-load-more-alert"
                actionLabel={t("globalSearch.retry")}
                onAction={() => void onLoadMoreSubtitles()}
              >
                {t("globalSearch.errors.subtitleLoadMoreFailed")}
              </InlineAlert>
            ) : (
              <button
                type="button"
                className="global-search-load-more"
                aria-busy={subtitleLoadingMore || undefined}
                disabled={subtitleLoadingMore}
                onClick={() => void onLoadMoreSubtitles()}
              >
                {subtitleLoadingMore && <LoaderCircle className="spinning" size={13} />}
                {t(subtitleLoadingMore ? "conversations.searching" : "conversations.searchMore")}
              </button>
            )
          )}
        </section>
      )}

      {showConversations && visibleConversations.length > 0 && (
        <section className="global-search-section global-search-results-section">
          <div className="global-search-section-header">
            <span><MessageSquare size={13} aria-hidden="true" />{t("globalSearch.tabs.conversations")}</span>
            {showAll && totalConversationCount > visibleConversations.length && (
              <button type="button" onClick={() => onSelectTab("conversations")}>
                {t("globalSearch.viewAllCount", { count: totalConversationCount })}
              </button>
            )}
          </div>
          <div className="global-search-section-items">
            {visibleConversations.map((conversation) => (
              <button
                key={conversation.id}
                type="button"
                data-result-id={`conv:${conversation.id}`}
                className={`global-search-item${activeActionId === `conv:${conversation.id}` ? " is-keyboard-active" : ""}`}
                onClick={() => onActivateConversation(conversation)}
              >
                <span className="global-search-item-meta">
                  <strong><HighlightedText text={conversation.title} query={trimmedQuery} /></strong>
                  <time>{conversationTime(conversation.startedAt, locale, t("date.today"), t("date.yesterday"), timeFormatPreference)}</time>
                </span>
                <span className="global-search-item-sub">
                  {t("conversations.subtitleCount", { count: conversation.subtitleCount })}
                </span>
              </button>
            ))}
          </div>
        </section>
      )}

      {showLearning && learningFailed && (
        <InlineAlert
          tone="error"
          compact
          className="global-search-alert"
          actionLabel={t("globalSearch.retry")}
          onAction={() => onRetryDomain("learning")}
        >
          {t("globalSearch.errors.learningFailed")}
        </InlineAlert>
      )}

      {showLearning && !learningFailed && (visibleLearning.length > 0 || (tab === "learning" && (learningPending || learningLoading))) && (
        <section className="global-search-section global-search-results-section">
          <div className="global-search-section-header">
            <span>
              <GraduationCap size={13} aria-hidden="true" />
              {t("globalSearch.tabs.learning")}
              {learningLoading && visibleLearning.length > 0 && (
                <LoaderCircle className="spinning global-search-section-spinner" size={12} aria-hidden="true" />
              )}
            </span>
            {showAll && totalLearningCount > visibleLearning.length && (
              <button type="button" onClick={() => onSelectTab("learning")}>
                {t("globalSearch.viewAllCount", { count: totalLearningCount })}
              </button>
            )}
          </div>
          {visibleLearning.length > 0 ? (
            <div className={`global-search-section-items${learningLoading ? " is-refreshing" : ""}`}>
              {visibleLearning.map((item) => {
                const title = item.selected_text || item.working_text;
                const preview = item.source_translation || item.analysis_summary || "";
                return (
                  <button
                    key={item.id}
                    type="button"
                    data-result-id={`learn:${item.id}`}
                    className={`global-search-item${activeActionId === `learn:${item.id}` ? " is-keyboard-active" : ""}`}
                    onClick={() => onActivateLearning(item)}
                  >
                    <span className="global-search-item-meta">
                      <strong><HighlightedText text={title} query={trimmedQuery} /></strong>
                      <span className="global-search-badge">{t(`learning.statuses.${item.status}`)}</span>
                    </span>
                    {preview && preview !== title && (
                      <span className="global-search-item-sub">
                        <HighlightedSnippet text={preview} query={trimmedQuery} />
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          ) : (
            <p className="global-search-status" role="status">
              <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
            </p>
          )}
        </section>
      )}

      {showDictionary && dictionaryFailed && (
        <InlineAlert
          tone="error"
          compact
          className="global-search-alert"
          actionLabel={t("globalSearch.retry")}
          onAction={() => onRetryDomain("dictionary")}
        >
          {t("globalSearch.errors.dictionaryFailed")}
        </InlineAlert>
      )}

      {showDictionary && !dictionaryFailed && (visibleDictionary.length > 0 || (tab === "dictionary" && (dictionaryPending || dictionaryLoading))) && (
        <section className="global-search-section global-search-results-section">
          <div className="global-search-section-header">
            <span>
              <BookOpen size={13} aria-hidden="true" />
              {t("globalSearch.tabs.dictionary")}
              {dictionaryLoading && visibleDictionary.length > 0 && (
                <LoaderCircle className="spinning global-search-section-spinner" size={12} aria-hidden="true" />
              )}
            </span>
            {showAll && totalDictionaryCount > visibleDictionary.length && (
              <button type="button" onClick={() => onSelectTab("dictionary")}>
                {t("globalSearch.viewAllCount", { count: totalDictionaryCount })}
              </button>
            )}
          </div>
          {visibleDictionary.length > 0 ? (
            <div className={`global-search-section-items${dictionaryLoading ? " is-refreshing" : ""}`}>
              {visibleDictionary.map((entry, index) => {
                const key = dictEntryKey(entry, index);
                const expanded = expandedDictKey === key;
                const added = Boolean(addedDictKeys[key]);
                const adding = addingDictKey === key;
                const copyError = dictCopyErrors[key];
                const collectError = dictCollectErrors[key];
                return (
                  <div
                    key={key}
                    data-result-id={`dict:${key}`}
                    className={`global-search-dict-card${activeActionId === `dict:${key}` ? " is-keyboard-active" : ""}`}
                  >
                    <button
                      type="button"
                      className="global-search-dict-trigger"
                      aria-expanded={expanded}
                      onClick={() => setExpandedDictKey(expanded ? null : key)}
                    >
                      <span className="global-search-item-meta">
                        <strong>
                          {entry.term}
                          {entry.reading && entry.reading !== entry.term ? ` (${entry.reading})` : ""}
                        </strong>
                        {entry.dictionary && <span className="global-search-badge">{entry.dictionary}</span>}
                      </span>
                      <span className={`global-search-item-sub${expanded ? " is-expanded" : ""}`}>
                        {entry.definition}
                      </span>
                    </button>
                    <div
                      className="motion-reveal global-search-dict-reveal"
                      data-open={expanded}
                    >
                      <div className="motion-reveal-clip">
                        <div className="global-search-dict-actions">
                          <button
                            type="button"
                            className="secondary-button"
                            tabIndex={expanded ? 0 : -1}
                            onClick={() => void handleCopyDictionaryEntry(key, entry)}
                          >
                            {copiedDictKey === key ? <Check size={12} /> : <Copy size={12} />}
                            <span>{t(copiedDictKey === key ? "globalSearch.copied" : "globalSearch.copy")}</span>
                          </button>
                          {onCollectDictionaryEntry && (
                            <button
                              type="button"
                              className="secondary-button"
                              tabIndex={expanded ? 0 : -1}
                              disabled={adding || added}
                              onClick={() => {
                                setAddingDictKey(key);
                                setDictCollectErrors((prev) => {
                                  if (!(key in prev)) return prev;
                                  const next = { ...prev };
                                  delete next[key];
                                  return next;
                                });
                                void onCollectDictionaryEntry(entry)
                                  .then(() => setAddedDictKeys((prev) => ({ ...prev, [key]: true })))
                                  .catch((reason) => {
                                    setDictCollectErrors((prev) => ({
                                      ...prev,
                                      [key]: localizedError(reason, t, "dictionary.learning.failed"),
                                    }));
                                  })
                                  .finally(() => setAddingDictKey((c) => (c === key ? null : c)));
                              }}
                            >
                              {added ? <Check size={12} /> : <Plus size={12} />}
                              <span>{t(added ? "learning.actions.added" : "learning.actions.add")}</span>
                            </button>
                          )}
                        </div>
                        {copyError && (
                          <InlineAlert tone="error" compact className="global-search-dict-alert">
                            {copyError}
                          </InlineAlert>
                        )}
                        {collectError && (
                          <InlineAlert tone="error" compact className="global-search-dict-alert">
                            {collectError}
                          </InlineAlert>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <p className="global-search-status" role="status">
              <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
            </p>
          )}
        </section>
      )}

      {showSettings && (visibleSettings.length > 0 || visibleQuickActions.length > 0) && (
        <section className="global-search-section global-search-results-section">
          <div className="global-search-section-header">
            <span><SettingsIcon size={13} aria-hidden="true" />{t("globalSearch.tabs.settings")}</span>
          </div>
          <div className="global-search-section-items">
            {visibleQuickActions.map((action) => {
              const ActionIcon = QUICK_ACTION_ICONS[action.id];
              return (
                <button
                  key={action.id}
                  type="button"
                  data-result-id={`act:${action.id}`}
                  className={`global-search-item global-search-item-compact${activeActionId === `act:${action.id}` ? " is-keyboard-active" : ""}`}
                  onClick={() => onActivateQuickAction(action.id)}
                >
                  <span className="global-search-item-meta">
                    <strong>
                      <ActionIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                      <HighlightedText text={t(action.titleKey)} query={trimmedQuery} />
                    </strong>
                    <span className="global-search-badge">{t("globalSearch.quickAction")}</span>
                  </span>
                </button>
              );
            })}
            {visibleSettings.map((setting) => {
              const CategoryIcon = SETTINGS_CATEGORY_ICONS[setting.category];
              const breadcrumb = setting.pathKeys.map((key) => t(key)).join(" → ");
              return (
                <button
                  key={setting.id}
                  type="button"
                  data-result-id={`set:${setting.id}`}
                  className={`global-search-item global-search-item-compact${activeActionId === `set:${setting.id}` ? " is-keyboard-active" : ""}`}
                  onClick={() => onActivateSetting(setting)}
                >
                  <span className="global-search-item-meta">
                    <strong>
                      <CategoryIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                      <HighlightedText text={t(setting.titleKey)} query={trimmedQuery} />
                    </strong>
                    <span className="global-search-badge">
                      <HighlightedText text={breadcrumb} query={trimmedQuery} />
                    </span>
                  </span>
                  {setting.descriptionKey && (
                    <span className="global-search-item-sub">
                      <HighlightedText text={t(setting.descriptionKey)} query={trimmedQuery} />
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </section>
      )}

      {showAll && hasAnyAsyncPending && !hasAnyResults && (
        <p key="searching" className="global-search-status" role="status">
          <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
        </p>
      )}

      {!hasAnyAsyncPending && !hasAnyResults && !hasVisibleAsyncFailure && (
        hasTabSearchInput ? (
          <div key="no-results" className="global-search-empty-stack">
            <p className="global-search-empty">
              <SearchX size={16} aria-hidden="true" />
              <span>{t("conversations.searchEmpty")}</span>
            </p>
            {actions.onAskAi && !aiActive && (
              <button
                type="button"
                className="global-search-empty-ai-btn"
                onClick={actions.onAskAi}
              >
                <Bot size={13} aria-hidden="true" />
                <span>{t("globalSearch.ai.askOnEmpty")}</span>
                {aiShortcutLabel && <kbd>{aiShortcutLabel}</kbd>}
              </button>
            )}
          </div>
        ) : (
          <p key="prompt" className="global-search-empty">
            <Search size={15} aria-hidden="true" />
            <span>{t(`globalSearch.emptyPrompt.${tab}`)}</span>
          </p>
        )
      )}
    </>
  );
}

export const SubtitleResultRow = memo(function SubtitleResultRow({
  hit,
  query,
  conversationTitle,
  locale,
  timeFormatPreference,
  active,
  onSelect,
}: {
  hit: SubtitleSearchHit;
  query: string;
  conversationTitle?: string;
  locale: string;
  timeFormatPreference: ReturnType<typeof useTimeFormat>["timeFormatPreference"];
  active: boolean;
  onSelect: (hit: SubtitleSearchHit) => void;
}) {
  const { t } = useTranslation();
  const matchedTranslation = hit.subtitle.translations.find(
    (translation) => translation.text === hit.matched_text,
  );
  const speakerName = hit.subtitle.speaker?.display_name || hit.subtitle.speaker?.user_id;
  const sourceKey = hit.subtitle.source ?? "speaker";

  return (
    <button
      type="button"
      data-result-id={`sub:${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? ""}`}
      disabled={hit.subtitle.id === null || !hit.subtitle.conversation_id}
      className={`global-search-item${active ? " is-keyboard-active" : ""}`}
      onClick={() => onSelect(hit)}
    >
      <span className="global-search-item-meta">
        <strong>{conversationTitle ?? t("conversations.untitled")}</strong>
        <span className="global-search-item-tags">
          {speakerName && <span className="global-search-badge">{speakerName}</span>}
          <span className="global-search-badge">{t(`globalSearch.sources.${sourceKey}`)}</span>
          {hit.subtitle.language && (
            <span className="global-search-badge">{hit.subtitle.language.toUpperCase()}</span>
          )}
          <time>{timestamp(hit.subtitle.created_at, locale, timeFormatPreference)}</time>
        </span>
      </span>
      <span
        className="global-search-item-match"
        lang={contentLanguageTag(
          hit.matched_field === "original"
            ? hit.subtitle.language
            : matchedTranslation?.target_language,
        )}
      >
        <HighlightedSnippet text={hit.matched_text} query={query} />
      </span>
      {hit.matched_field === "translation" && (
        <span className="global-search-item-sub" lang={contentLanguageTag(hit.subtitle.language)}>
          {hit.subtitle.text}
        </span>
      )}
    </button>
  );
});

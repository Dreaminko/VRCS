import { useTranslation } from "react-i18next";
import {
  Clock,
  Compass,
  GraduationCap,
  MessageSquare,
  Subtitles,
  Trash2,
  type LucideIcon,
} from "lucide-react";

import type { ConversationSummary } from "../conversations/conversations";
import { SETTINGS_CATEGORY_ICONS } from "./GlobalSearchResults";
import type { RecentSearchItem } from "./recent-items";
import type { GlobalSearchTab } from "./types";

export type DiscoverEntry = {
  tab: GlobalSearchTab;
  icon: LucideIcon;
  titleKey: string;
  hintKey: string;
};

export function GlobalSearchHomeView({
  visibleRecents,
  clearingRecents,
  conversationMap,
  discoverEntries,
  activeActionId,
  onClearRecents,
  onActivateRecent,
  onSelectDiscoverTab,
}: {
  visibleRecents: RecentSearchItem[];
  clearingRecents: boolean;
  conversationMap: ReadonlyMap<string, ConversationSummary>;
  discoverEntries: DiscoverEntry[];
  activeActionId: string | null;
  onClearRecents: () => void;
  onActivateRecent: (item: RecentSearchItem) => void;
  onSelectDiscoverTab: (tab: GlobalSearchTab) => void;
}) {
  const { t } = useTranslation();

  return (
    <>
      {visibleRecents.length > 0 && (
        <div
          className="motion-reveal global-search-recents-reveal"
          data-open={!clearingRecents}
          inert={clearingRecents}
        >
          <div className="motion-reveal-clip">
            <section className="global-search-section">
              <div className="global-search-section-header">
                <span><Clock size={13} aria-hidden="true" />{t("globalSearch.sections.recentOpened")}</span>
                <button
                  type="button"
                  className="global-search-clear-recents"
                  disabled={clearingRecents}
                  onClick={onClearRecents}
                >
                  <Trash2 size={11} aria-hidden="true" />
                  <span>{t("globalSearch.sections.clearRecent")}</span>
                </button>
              </div>
              {visibleRecents.map((item) => {
                const liveConversation = item.kind === "conversation"
                  ? conversationMap.get(item.conversationId)
                  : undefined;
                const label = item.kind === "setting"
                  ? t(item.titleKey)
                  : liveConversation?.title || item.title;
                const hint = item.kind === "setting"
                  ? item.pathKeys.map((key) => t(key)).join(" → ")
                  : item.kind === "subtitle"
                    ? item.subtitle || t("globalSearch.tabs.subtitles")
                    : item.kind === "conversation"
                      ? t("globalSearch.tabs.conversations")
                      : t("globalSearch.tabs.learning");
                const ItemIcon = item.kind === "setting"
                  ? SETTINGS_CATEGORY_ICONS[item.category]
                  : item.kind === "subtitle"
                    ? Subtitles
                    : item.kind === "learning"
                      ? GraduationCap
                      : MessageSquare;
                return (
                  <button
                    key={item.key}
                    type="button"
                    data-result-id={`rec:${item.key}`}
                    className={`global-search-item global-search-item-compact${activeActionId === `rec:${item.key}` ? " is-keyboard-active" : ""}`}
                    onClick={() => onActivateRecent(item)}
                  >
                    <span className="global-search-item-meta">
                      <strong>
                        <ItemIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                        <span>{label}</span>
                      </strong>
                      <span className="global-search-item-hint">{hint}</span>
                    </span>
                  </button>
                );
              })}
            </section>
          </div>
        </div>
      )}

      <section className="global-search-section">
        <div className="global-search-section-header">
          <span><Compass size={13} aria-hidden="true" />{t("globalSearch.sections.discover")}</span>
        </div>
        {discoverEntries.map((entry) => {
          const DiscoverIcon = entry.icon;
          return (
            <button
              key={entry.tab}
              type="button"
              data-result-id={`disc:${entry.tab}`}
              className={`global-search-item global-search-item-compact${activeActionId === `disc:${entry.tab}` ? " is-keyboard-active" : ""}`}
              onClick={() => onSelectDiscoverTab(entry.tab)}
            >
              <span className="global-search-item-meta">
                <strong>
                  <DiscoverIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                  <span>{t(entry.titleKey)}</span>
                </strong>
                <span className="global-search-item-hint">{t(entry.hintKey)}</span>
              </span>
            </button>
          );
        })}
      </section>
    </>
  );
}

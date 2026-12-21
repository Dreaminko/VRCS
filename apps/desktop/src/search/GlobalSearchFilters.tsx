import { useMemo } from "react";
import {
  ArrowUpDown,
  AudioLines,
  CalendarDays,
  Languages,
  RotateCcw,
  ScanSearch,
  Users,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { isPlayerUserId } from "../capture/player-selection";
import { DropdownField } from "../shared/ui/DropdownField";
import type { Subtitle, SubtitleMatchField, SubtitleSearchFacets, SubtitleSearchSort } from "../subtitles/types";
import {
  canonicalLanguageTag,
  languageSearchText,
  localizedLanguageName,
  translationLanguage,
} from "../translation/translation-languages";
import type { GlobalSearchDatePreset, GlobalSearchSubtitleFilters } from "./types";

const SOURCE_VALUES: Array<NonNullable<Subtitle["source"]>> = [
  "speaker",
  "microphone",
  "chatbox",
  "vrchat_chatbox",
  "world",
];

function formatLanguageLabel(code: string, locale: string): string {
  const normalized = code.trim().replace(/_/g, "-");
  if (!normalized) return code;
  const canonical = canonicalLanguageTag(normalized) ?? normalized;
  return localizedLanguageName(canonical, locale);
}

export function GlobalSearchFilters({
  filters,
  facets,
  visible = true,
  expanded,
  hasSelectedConversation,
  activeFilterCount,
  onChange,
  onReset,
}: {
  filters: GlobalSearchSubtitleFilters;
  facets: SubtitleSearchFacets;
  visible?: boolean;
  expanded: boolean;
  hasSelectedConversation: boolean;
  activeFilterCount: number;
  onChange: (updater: (current: GlobalSearchSubtitleFilters) => GlobalSearchSubtitleFilters) => void;
  onReset: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";

  const sourceOptions = useMemo(() => [
    { value: "", label: t("globalSearch.filters.allSources") },
    ...SOURCE_VALUES.map((source) => ({ value: source, label: t(`globalSearch.sources.${source}`) })),
  ], [t]);

  const speakerOptions = useMemo(() => [
    { value: "", label: t("globalSearch.filters.allSpeakers") },
    ...facets.speakers
      .filter((speaker) => Boolean(speaker.display_name?.trim()) || isPlayerUserId(speaker.user_id))
      .map((speaker) => ({
        value: speaker.id,
        label: speaker.display_name?.trim() || speaker.user_id || "",
        searchText: [speaker.display_name, speaker.user_id].filter(Boolean).join(" "),
      })),
  ], [facets.speakers, t]);

  const languageOptions = useMemo(() => {
    const codes = Array.from(new Set([
      ...facets.languages,
      ...(filters.language ? [filters.language] : []),
    ].filter(Boolean)));
    const mapped = codes.map((lang) => {
      const normalized = lang.trim().replace(/_/g, "-");
      const canonical = canonicalLanguageTag(normalized) ?? normalized;
      const localizedName = formatLanguageLabel(lang, locale);
      const known = translationLanguage(canonical);
      return {
        value: lang,
        label: localizedName,
        searchText: known ? `${languageSearchText(known, locale)} ${lang}` : `${localizedName} ${lang}`,
      };
    });
    mapped.sort((a, b) => a.label.localeCompare(b.label, locale));
    return [
      { value: "", label: t("globalSearch.filters.allLanguages") },
      ...mapped,
    ];
  }, [facets.languages, filters.language, locale, t]);

  const matchInOptions = useMemo(() => [
    { value: "all", label: t("globalSearch.matchIn.all") },
    { value: "original", label: t("globalSearch.matchIn.original") },
    { value: "translation", label: t("globalSearch.matchIn.translation") },
  ], [t]);

  const dateOptions = useMemo(() => [
    { value: "all", label: t("globalSearch.date.all") },
    { value: "today", label: t("globalSearch.date.today") },
    { value: "week", label: t("globalSearch.date.week") },
    { value: "month", label: t("globalSearch.date.month") },
  ], [t]);

  const sortOptions = useMemo(() => [
    { value: "relevance", label: t("globalSearch.sort.relevance") },
    { value: "newest", label: t("globalSearch.sort.newest") },
    { value: "oldest", label: t("globalSearch.sort.oldest") },
  ], [t]);

  const chips: Array<{ key: string; label: string; clear: () => void }> = [];
  if (filters.currentConversationOnly && hasSelectedConversation) {
    chips.push({
      key: "conv",
      label: t("globalSearch.filters.currentConversation"),
      clear: () => onChange((c) => ({ ...c, currentConversationOnly: false })),
    });
  }
  if (filters.source) {
    chips.push({
      key: "source",
      label: t(`globalSearch.sources.${filters.source}`),
      clear: () => onChange((c) => ({ ...c, source: "" })),
    });
  }
  if (filters.speakerId) {
    const sp = facets.speakers.find((item) => item.id === filters.speakerId);
    const label = sp?.display_name?.trim() || sp?.user_id || filters.speakerId.replace(/^name:/, "");
    chips.push({
      key: "speaker",
      label: `${t("globalSearch.filters.speaker")}: ${label}`,
      clear: () => onChange((c) => ({ ...c, speakerId: "" })),
    });
  }
  if (filters.language) {
    chips.push({
      key: "language",
      label: `${t("globalSearch.filters.language")}: ${formatLanguageLabel(filters.language, locale)}`,
      clear: () => onChange((c) => ({ ...c, language: "" })),
    });
  }
  if (filters.matchIn !== "all") {
    chips.push({
      key: "matchIn",
      label: t(`globalSearch.matchIn.${filters.matchIn}`),
      clear: () => onChange((c) => ({ ...c, matchIn: "all" })),
    });
  }
  if (filters.datePreset !== "all") {
    chips.push({
      key: "date",
      label: t(`globalSearch.date.${filters.datePreset}`),
      clear: () => onChange((c) => ({ ...c, datePreset: "all" })),
    });
  }
  if (filters.sort !== "relevance") {
    chips.push({
      key: "sort",
      label: t(`globalSearch.sort.${filters.sort}`),
      clear: () => onChange((c) => ({ ...c, sort: "relevance" })),
    });
  }

  const showExpanded = visible && expanded;
  const showChips = visible && !expanded && chips.length > 0;
  const hasVisibleContent = showExpanded || showChips;

  return (
    <div
      className={`global-search-filters${hasVisibleContent ? " has-content" : ""}`}
      data-floating-boundary
    >
      <div className="motion-reveal global-search-filter-reveal" data-open={showExpanded}>
        <div className="motion-reveal-clip">
          <div className="global-search-filter-grid" inert={!showExpanded}>
            <button
              type="button"
              disabled={!hasSelectedConversation}
              aria-pressed={filters.currentConversationOnly && hasSelectedConversation}
              className={`global-search-filter-toggle${filters.currentConversationOnly && hasSelectedConversation ? " is-active" : ""}`}
              onClick={() => onChange((c) => ({ ...c, currentConversationOnly: !c.currentConversationOnly }))}
            >
              {t("globalSearch.filters.currentConversation")}
            </button>

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={220}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              icon={<AudioLines size={14} />}
              label={t("globalSearch.filters.source")}
              value={filters.source}
              options={sourceOptions}
              onChange={(value) => onChange((c) => ({
                ...c,
                source: value as NonNullable<Subtitle["source"]> | "",
              }))}
            />

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={220}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              searchable={facets.speakers.length > 6}
              searchPlaceholder={t("globalSearch.filters.speaker")}
              emptyLabel={t("globalSearch.filters.speakerEmpty")}
              icon={<Users size={14} />}
              label={t("globalSearch.filters.speaker")}
              value={filters.speakerId}
              options={speakerOptions}
              onChange={(value) => onChange((c) => ({ ...c, speakerId: value }))}
            />

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={220}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              searchable={facets.languages.length > 6}
              searchPlaceholder={t("globalSearch.filters.language")}
              emptyLabel={t("globalSearch.filters.languageEmpty")}
              icon={<Languages size={14} />}
              label={t("globalSearch.filters.language")}
              value={filters.language}
              options={languageOptions}
              onChange={(value) => onChange((c) => ({ ...c, language: value }))}
            />

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={200}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              icon={<ScanSearch size={14} />}
              label={t("globalSearch.filters.matchIn")}
              value={filters.matchIn}
              options={matchInOptions}
              onChange={(value) => onChange((c) => ({
                ...c,
                matchIn: value as SubtitleMatchField,
              }))}
            />

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={164}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              icon={<CalendarDays size={14} />}
              label={t("globalSearch.filters.dateRange")}
              value={filters.datePreset}
              options={dateOptions}
              onChange={(value) => onChange((c) => ({
                ...c,
                datePreset: value as GlobalSearchDatePreset,
              }))}
            />

            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={164}
              floatingAlign="center"
              menuClassName="global-search-dropdown-menu"
              icon={<ArrowUpDown size={14} />}
              label={t("globalSearch.filters.sort")}
              value={filters.sort}
              options={sortOptions}
              onChange={(value) => onChange((c) => ({
                ...c,
                sort: value as SubtitleSearchSort,
              }))}
            />

            {activeFilterCount > 0 && (
              <button
                type="button"
                className="global-search-filter-reset"
                onClick={onReset}
              >
                <RotateCcw size={12} aria-hidden="true" />
                <span>{t("globalSearch.filters.reset")}</span>
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="motion-reveal global-search-chips-reveal" data-open={showChips}>
        <div className="motion-reveal-clip">
          <div className="global-search-filter-chips" inert={!showChips}>
            {chips.map((chip) => (
              <button
                key={chip.key}
                type="button"
                className="global-search-chip"
                onClick={chip.clear}
              >
                <span>{chip.label}</span>
                <X size={12} aria-hidden="true" />
              </button>
            ))}
            <button type="button" className="global-search-chip reset" onClick={onReset}>
              <span>{t("globalSearch.filters.reset")}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

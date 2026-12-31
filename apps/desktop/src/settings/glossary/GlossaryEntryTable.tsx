import { ArrowDown, ArrowUp, BookOpen, ChevronDown, ChevronRight, FileUp, Plus, Search, SearchX, Trash2 } from "lucide-react";
import { Fragment, memo, useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { Popconfirm } from "../../shared/ui/Popconfirm";
import { useUndoToast } from "../../shared/ui/UndoToast";
import { restoreListItemAtIndex } from "../../shared/ui/undo-list";
import { TRANSLATION_LANGUAGES, localizedLanguageName } from "../../translation/translation-languages";
import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import {
  applyGlossaryEntryBulkAction,
  isKeepOriginalEntry,
  visibleGlossaryEntries,
  type GlossaryEntryBulkAction,
  type GlossaryEntryCategoryFilter,
  type GlossaryEntryMappingFilter,
  type GlossaryEntrySortDirection,
  type GlossaryEntrySortKey,
} from "./glossary-entry-table";
import {
  GLOSSARY_CATEGORIES,
  MAX_GLOSSARY_ENTRIES,
  MAX_GLOSSARY_NOTE_LENGTH,
  MAX_GLOSSARY_TERM_LENGTH,
  canonicalGlossaryLanguageTag,
  glossaryEntryDraft,
  glossaryEntryIssues,
  type GlossaryEntryDraft,
} from "./glossary-utils";

const VIRTUALIZE_THRESHOLD = 80;
const ROW_HEIGHT = 46;
const DETAIL_ROW_HEIGHT = 86;
const OVERSCAN_ROWS = 8;
const EMPTY_ISSUES: ReturnType<typeof glossaryEntryIssues> = [];
const EMPTY_ISSUE_CELL_MAP = new Map<string, string>();

interface GlossaryEntryTableProps {
  entries: GlossaryEntryDraft[];
  targetLanguages?: string[];
  fileInputRef: RefObject<HTMLInputElement | null>;
  saving: boolean;
  showValidation: boolean;
  onChange: (entries: GlossaryEntryDraft[]) => void;
}

export function GlossaryEntryTable({
  entries,
  targetLanguages = ["zh-Hans"],
  fileInputRef,
  saving,
  showValidation,
  onChange,
}: GlossaryEntryTableProps) {
  const { i18n, t } = useTranslation();
  const { showUndoToast } = useUndoToast();
  const tableScrollRef = useRef<HTMLDivElement>(null);
  const entriesRef = useRef(entries);
  entriesRef.current = entries;
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<GlossaryEntryCategoryFilter>("all");
  const [mapping, setMapping] = useState<GlossaryEntryMappingFilter>("all");
  const [sortKey, setSortKey] = useState<GlossaryEntrySortKey>("position");
  const [sortDirection, setSortDirection] = useState<GlossaryEntrySortDirection>("asc");
  const [selectedRowIds, setSelectedRowIds] = useState<Set<string>>(() => new Set());
  const [expandedRowIds, setExpandedRowIds] = useState<Set<string>>(() => new Set());
  const [addedLanguages, setAddedLanguages] = useState<string[]>([]);
  const [bulkAction, setBulkAction] = useState<GlossaryEntryBulkAction | "">("");
  const [pendingRemoval, setPendingRemoval] = useState<ReadonlySet<string> | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(420);
  const scrollFrameRef = useRef<number | null>(null);
  const prevVisibleLanguagesRef = useRef<string[]>([]);

  const visibleLanguages = useMemo(() => {
    const langs: string[] = [];
    const seen = new Set<string>();
    const add = (raw: string) => {
      const code = canonicalGlossaryLanguageTag(raw) ?? raw.trim();
      if (code && !seen.has(code)) {
        seen.add(code);
        langs.push(code);
      }
    };
    targetLanguages.forEach(add);
    entries.forEach((entry) => Object.keys(entry.targets).forEach(add));
    addedLanguages.forEach(add);
    const next = langs.length ? langs : ["zh-Hans"];
    const prev = prevVisibleLanguagesRef.current;
    if (prev.length === next.length && prev.every((lang, i) => lang === next[i])) {
      return prev;
    }
    prevVisibleLanguagesRef.current = next;
    return next;
  }, [addedLanguages, entries, targetLanguages]);

  const addableLanguageOptions = useMemo<DropdownOption[]>(() => {
    const active = new Set(visibleLanguages);
    return [
      { value: "", label: t("settings.glossary.addLanguageColumn") },
      ...TRANSLATION_LANGUAGES
        .filter((lang) => !active.has(lang.code))
        .map((lang) => ({
          value: lang.code,
          label: `${localizedLanguageName(lang.code, i18n.language)} (${lang.code})`,
        })),
    ];
  }, [i18n.language, t, visibleLanguages]);

  const sourceLangOptions = useMemo<DropdownOption[]>(() => [
    { value: "", label: t("settings.glossary.anySourceLanguage") },
    ...TRANSLATION_LANGUAGES.map((lang) => ({
      value: lang.code,
      label: `${localizedLanguageName(lang.code, i18n.language)} (${lang.code})`,
    })),
  ], [i18n.language, t]);

  const categoryOptions = useMemo<DropdownOption[]>(() => GLOSSARY_CATEGORIES.map((value) => ({
    value,
    label: t(`settings.glossary.glossaryCategories.${value}`),
  })), [t]);
  const categoryFilterOptions = useMemo<DropdownOption[]>(() => [
    { value: "all", label: t("settings.glossary.table.allCategories") },
    ...categoryOptions,
  ], [categoryOptions, t]);
  const mappingOptions = useMemo<DropdownOption[]>(() => [
    { value: "all", label: t("settings.glossary.table.allMappings") },
    { value: "translated", label: t("settings.glossary.table.fixedTranslations") },
    { value: "original", label: t("settings.glossary.keepOriginal") },
  ], [t]);
  const bulkActionOptions = useMemo<DropdownOption[]>(() => [
    { value: "", label: t("settings.glossary.table.chooseBulkAction") },
    ...categoryOptions.map((option) => ({
      value: `category:${option.value}`,
      label: t("settings.glossary.table.setCategory", { category: option.label }),
    })),
    { value: "target:keep", label: t("settings.glossary.table.setKeepOriginal") },
    { value: "target:translate", label: t("settings.glossary.table.setFixedTranslation") },
    { value: "case:sensitive", label: t("settings.glossary.table.setCaseSensitive") },
    { value: "case:insensitive", label: t("settings.glossary.table.setCaseInsensitive") },
  ], [categoryOptions, t]);

  const visibleRows = useMemo(() => visibleGlossaryEntries(
    entries,
    query,
    category,
    mapping,
    sortKey,
    sortDirection,
    visibleLanguages[0],
  ), [category, entries, mapping, query, sortDirection, sortKey, visibleLanguages]);
  const issues = useMemo(
    () => (showValidation ? glossaryEntryIssues(entries, t) : EMPTY_ISSUES),
    [entries, showValidation, t],
  );
  const issueByCell = useMemo(() => {
    if (!showValidation || issues.length === 0) return EMPTY_ISSUE_CELL_MAP;
    return new Map(issues.map((issue) => {
      const rowId = entries[issue.row - 1]?.rowId;
      return [`${rowId}:${issue.field}`, issue.message];
    }));
  }, [entries, issues, showValidation]);
  const visibleRowIds = useMemo(() => visibleRows.map(({ entry }) => entry.rowId), [visibleRows]);
  const allVisibleSelected = visibleRowIds.length > 0
    && visibleRowIds.every((rowId) => selectedRowIds.has(rowId));
  const someVisibleSelected = visibleRowIds.some((rowId) => selectedRowIds.has(rowId));

  useEffect(() => {
    const element = tableScrollRef.current;
    if (!element) return;
    const syncHeight = () => {
      if (element.clientHeight > 0) setViewportHeight(element.clientHeight);
    };
    syncHeight();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(syncHeight);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) {
      window.cancelAnimationFrame(scrollFrameRef.current);
      scrollFrameRef.current = null;
    }
  }, []);

  const rowTops = useMemo(() => {
    if (visibleRows.length < VIRTUALIZE_THRESHOLD) return null;
    const tops = new Array<number>(visibleRows.length + 1);
    tops[0] = 0;
    for (let i = 0; i < visibleRows.length; i += 1) {
      const h = ROW_HEIGHT + (expandedRowIds.has(visibleRows[i].entry.rowId) ? DETAIL_ROW_HEIGHT : 0);
      tops[i + 1] = tops[i] + h;
    }
    return tops;
  }, [expandedRowIds, visibleRows]);

  const virtualMetrics = useMemo(() => {
    if (!rowTops || visibleRows.length < VIRTUALIZE_THRESHOLD) {
      return {
        virtualized: false,
        startIndex: 0,
        endIndex: visibleRows.length,
        topSpacer: 0,
        bottomSpacer: 0,
      };
    }
    const totalHeight = rowTops[visibleRows.length];
    const findIndexAt = (offset: number) => {
      let lo = 0;
      let hi = visibleRows.length - 1;
      while (lo <= hi) {
        const mid = (lo + hi) >> 1;
        if (rowTops[mid + 1] <= offset) lo = mid + 1;
        else hi = mid - 1;
      }
      return Math.min(lo, visibleRows.length - 1);
    };
    const firstVisible = findIndexAt(scrollTop);
    const lastVisible = findIndexAt(scrollTop + viewportHeight);
    const startIndex = Math.max(0, firstVisible - OVERSCAN_ROWS);
    const endIndex = Math.min(visibleRows.length, lastVisible + 1 + OVERSCAN_ROWS);
    return {
      virtualized: true,
      startIndex,
      endIndex,
      topSpacer: rowTops[startIndex],
      bottomSpacer: Math.max(0, totalHeight - rowTops[endIndex]),
    };
  }, [rowTops, scrollTop, viewportHeight, visibleRows.length]);

  const renderedRows = useMemo(
    () => (virtualMetrics.virtualized
      ? visibleRows.slice(virtualMetrics.startIndex, virtualMetrics.endIndex)
      : visibleRows),
    [virtualMetrics.endIndex, virtualMetrics.startIndex, virtualMetrics.virtualized, visibleRows],
  );
  const colSpan = 7 + visibleLanguages.length;

  useEffect(() => {
    const validRowIds = new Set(entries.map((entry) => entry.rowId));
    setSelectedRowIds((current) => {
      const next = new Set([...current].filter((rowId) => validRowIds.has(rowId)));
      return next.size === current.size ? current : next;
    });
  }, [entries]);

  useEffect(() => {
    const firstIssue = issues[0];
    if (!showValidation || !firstIssue) return;
    const rowId = entries[firstIssue.row - 1]?.rowId;
    if (!rowId) return;
    setQuery("");
    setCategory("all");
    setMapping("all");
    setSortKey("position");
    const scroller = tableScrollRef.current;
    if (scroller && visibleRows.length >= VIRTUALIZE_THRESHOLD) {
      scroller.scrollTop = Math.max(0, (firstIssue.row - 1) * ROW_HEIGHT - 120);
      setScrollTop(scroller.scrollTop);
    }
    window.requestAnimationFrame(() => window.requestAnimationFrame(() => {
      const cell = tableScrollRef.current?.querySelector<HTMLElement>(
        `[data-row-id="${rowId}"] [data-field="${firstIssue.field}"]`,
      );
      cell?.scrollIntoView({ block: "center", inline: "nearest" });
      cell?.focus({ preventScroll: true });
    }));
  }, [entries, issues, showValidation]);

  const toggleRowSelection = useCallback((rowId: string) => {
    setSelectedRowIds((current) => {
      const next = new Set(current);
      if (next.has(rowId)) next.delete(rowId);
      else next.add(rowId);
      return next;
    });
  }, []);
  const toggleRowExpanded = useCallback((rowId: string) => {
    setExpandedRowIds((current) => {
      const next = new Set(current);
      if (next.has(rowId)) next.delete(rowId);
      else next.add(rowId);
      return next;
    });
  }, []);
  const updateEntry = useCallback((rowId: string, patch: Partial<GlossaryEntryDraft>) => {
    onChangeRef.current(entriesRef.current.map((entry) => (
      entry.rowId === rowId ? { ...entry, ...patch } : entry
    )));
  }, []);
  const removeEntry = useCallback((rowId: string) => {
    const latest = entriesRef.current;
    const removedIndex = latest.findIndex((item) => item.rowId === rowId);
    if (removedIndex === -1) return;
    const removedEntry = structuredClone(latest[removedIndex]);
    onChangeRef.current(latest.filter((item) => item.rowId !== rowId));
    setSelectedRowIds((current) => {
      if (!current.has(rowId)) return current;
      const next = new Set(current);
      next.delete(rowId);
      return next;
    });
    const term = removedEntry.source.trim();
    showUndoToast({
      message: term
        ? t("settings.glossary.table.entryDeletedToast", { term })
        : t("settings.glossary.table.entryDeletedGenericToast"),
      onUndo: () => {
        const current = entriesRef.current;
        const nextEntries = restoreListItemAtIndex(
          current,
          removedEntry,
          removedIndex,
          (item) => item.rowId === removedEntry.rowId,
          MAX_GLOSSARY_ENTRIES,
        );
        if (nextEntries !== current) {
          onChangeRef.current(nextEntries);
        }
      },
    });
  }, [showUndoToast, t]);
  const requestRemoval = (rowIds: ReadonlySet<string>) => {
    if (rowIds.size) setPendingRemoval(new Set(rowIds));
  };
  const bulkDeleteButtonRef = useRef<HTMLButtonElement>(null);
  const confirmRemoval = () => {
    if (!pendingRemoval) return;
    onChange(entries.filter((entry) => !pendingRemoval.has(entry.rowId)));
    setSelectedRowIds(new Set());
    setPendingRemoval(null);
  };
  const updateSort = (nextKey: GlossaryEntrySortKey) => {
    if (nextKey === "position") {
      setSortKey("position");
      setSortDirection("asc");
      return;
    }
    if (sortKey === nextKey) {
      setSortDirection((current) => current === "asc" ? "desc" : "asc");
      return;
    }
    setSortKey(nextKey);
    setSortDirection("asc");
  };

  return (
    <div className="glossary-entry-workspace">
      <div className="glossary-entry-toolbar">
        <div className="glossary-entry-search">
          <Search size={14} aria-hidden="true" />
          <input
            type="search"
            value={query}
            disabled={saving}
            aria-label={t("settings.glossary.table.search")}
            placeholder={t("settings.glossary.table.searchPlaceholder")}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
        <DropdownField
          compact
          floating
          floatingLayer="dialog"
          label={t("settings.glossary.glossaryCategory")}
          value={category}
          options={categoryFilterOptions}
          disabled={saving}
          onChange={(value) => setCategory(value as GlossaryEntryCategoryFilter)}
        />
        <DropdownField
          compact
          floating
          floatingLayer="dialog"
          label={t("settings.glossary.table.mappingFilter")}
          value={mapping}
          options={mappingOptions}
          disabled={saving}
          onChange={(value) => setMapping(value as GlossaryEntryMappingFilter)}
        />
        <div className="glossary-entry-toolbar-actions">
          {addableLanguageOptions.length > 1 && (
            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={210}
              label={t("settings.glossary.addLanguageColumn")}
              value=""
              options={addableLanguageOptions}
              disabled={saving}
              onChange={(value) => {
                if (value) setAddedLanguages((current) => (current.includes(value) ? current : [...current, value]));
              }}
            />
          )}
          <button
            className="secondary-button"
            type="button"
            disabled={saving}
            onClick={() => fileInputRef.current?.click()}
          >
            <FileUp size={14} aria-hidden="true" />
            {t("settings.glossary.importGlossaryJson")}
          </button>
          <button
            className="secondary-button"
            type="button"
            disabled={saving || entries.length >= MAX_GLOSSARY_ENTRIES}
            onClick={() => {
              setQuery("");
              setCategory("all");
              setMapping("all");
              setSortKey("position");
              onChange([...entries, glossaryEntryDraft()]);
              window.requestAnimationFrame(() => {
                const scroller = tableScrollRef.current;
                if (scroller) {
                  scroller.scrollTop = scroller.scrollHeight;
                  setScrollTop(scroller.scrollTop);
                }
              });
            }}
          >
            <Plus size={14} aria-hidden="true" />
            {t("settings.glossary.addGlossaryEntry")}
          </button>
        </div>
      </div>

      <div
        className="glossary-entry-table-scroll"
        ref={tableScrollRef}
        data-floating-boundary
        onScroll={(event) => {
          if (visibleRows.length < VIRTUALIZE_THRESHOLD) return;
          const scroller = event.currentTarget;
          if (scrollFrameRef.current !== null) return;
          scrollFrameRef.current = window.requestAnimationFrame(() => {
            scrollFrameRef.current = null;
            setScrollTop(scroller.scrollTop);
          });
        }}
      >
        <table className="glossary-entry-table">
          <thead>
            <tr>
              <th className="glossary-entry-select-cell" scope="col">
                <SelectionCheckbox
                  checked={allVisibleSelected}
                  indeterminate={!allVisibleSelected && someVisibleSelected}
                  disabled={saving || visibleRows.length === 0}
                  label={t("settings.glossary.table.selectVisible")}
                  onChange={() => setSelectedRowIds((current) => {
                    const next = new Set(current);
                    if (allVisibleSelected) visibleRowIds.forEach((rowId) => next.delete(rowId));
                    else visibleRowIds.forEach((rowId) => next.add(rowId));
                    return next;
                  })}
                />
              </th>
              <SortableHeader
                className="glossary-entry-position-cell"
                label="#"
                sortKey="position"
                activeSortKey={sortKey}
                direction={sortDirection}
                onSort={updateSort}
              />
              <SortableHeader label={t("settings.glossary.glossarySource")} sortKey="source" activeSortKey={sortKey} direction={sortDirection} onSort={updateSort} />
              {visibleLanguages.map((lang) => (
                <th key={lang} scope="col" className="glossary-entry-target-col">
                  <span>{localizedLanguageName(lang, i18n.language)}</span>
                </th>
              ))}
              <SortableHeader className="glossary-entry-category-cell" label={t("settings.glossary.glossaryCategory")} sortKey="category" activeSortKey={sortKey} direction={sortDirection} onSort={updateSort} />
              <th className="glossary-entry-toggle-cell" scope="col">{t("settings.glossary.keepOriginal")}</th>
              <th className="glossary-entry-toggle-cell" scope="col">{t("settings.glossary.caseSensitive")}</th>
              <th className="glossary-entry-action-cell" scope="col" aria-label={t("settings.glossary.table.actions")} />
            </tr>
          </thead>
          <tbody>
            {virtualMetrics.topSpacer > 0 && (
              <tr className="glossary-virtual-spacer" aria-hidden="true">
                <td colSpan={colSpan} style={{ height: virtualMetrics.topSpacer }} />
              </tr>
            )}
            {renderedRows.map(({ entry, index }) => (
              <GlossaryEntryRow
                key={entry.rowId}
                entry={entry}
                position={index + 1}
                visibleLanguages={visibleLanguages}
                selected={selectedRowIds.has(entry.rowId)}
                expanded={expandedRowIds.has(entry.rowId)}
                saving={saving}
                categoryOptions={categoryOptions}
                sourceLangOptions={sourceLangOptions}
                sourceIssue={showValidation ? issueByCell.get(`${entry.rowId}:source`) : undefined}
                targetIssue={showValidation ? issueByCell.get(`${entry.rowId}:target`) : undefined}
                onSelect={toggleRowSelection}
                onToggleExpand={toggleRowExpanded}
                onUpdate={updateEntry}
                onRemove={removeEntry}
              />
            ))}
            {virtualMetrics.bottomSpacer > 0 && (
              <tr className="glossary-virtual-spacer" aria-hidden="true">
                <td colSpan={colSpan} style={{ height: virtualMetrics.bottomSpacer }} />
              </tr>
            )}
          </tbody>
        </table>
        {visibleRows.length === 0 && (
          <div className="glossary-dialog-empty">
            {entries.length ? <SearchX size={18} aria-hidden="true" /> : <BookOpen size={18} aria-hidden="true" />}
            <span>{entries.length
              ? t("settings.glossary.table.noMatchingEntries")
              : t("settings.glossary.noGlossaryEntries")}</span>
          </div>
        )}
      </div>

      <div className="glossary-entry-statusbar">
        <span>{t("settings.glossary.table.visibleCount", { visible: visibleRows.length, total: entries.length })}</span>
        {selectedRowIds.size > 0 ? (
          <div className="glossary-entry-bulk-actions">
            <strong>{t("settings.glossary.table.selectedCount", { count: selectedRowIds.size })}</strong>
            <DropdownField
              compact
              floating
              floatingLayer="dialog"
              floatingWidth={200}
              label={t("settings.glossary.table.bulkAction")}
              value={bulkAction}
              options={bulkActionOptions}
              disabled={saving}
              onChange={(value) => setBulkAction(value as GlossaryEntryBulkAction | "")}
            />
            <button
              className="secondary-button"
              type="button"
              disabled={saving || !bulkAction}
              onClick={() => {
                if (!bulkAction) return;
                onChange(applyGlossaryEntryBulkAction(entries, selectedRowIds, bulkAction));
              }}
            >
              {t("settings.glossary.table.applyBulkAction")}
            </button>
            <button
              ref={bulkDeleteButtonRef}
              className="api-row-icon-button api-danger-button"
              type="button"
              disabled={saving}
              aria-label={t("settings.glossary.table.deleteSelected")}
              data-tooltip={t("settings.glossary.table.deleteSelected")}
              onClick={() => requestRemoval(selectedRowIds)}
            >
              <Trash2 size={15} aria-hidden="true" />
            </button>
          </div>
        ) : (
          <small>{t("settings.glossary.glossaryEntryLimit", { count: MAX_GLOSSARY_ENTRIES })}</small>
        )}
      </div>
      <Popconfirm
        open={Boolean(pendingRemoval)}
        anchorRef={bulkDeleteButtonRef}
        title={t("common.delete")}
        message={t("settings.glossary.table.confirmDeleteEntries", { count: pendingRemoval?.size ?? 0 })}
        confirmLabel={t("settings.glossary.table.deleteSelected")}
        icon={<Trash2 size={15} />}
        returnFocusRef={bulkDeleteButtonRef}
        onClose={() => setPendingRemoval(null)}
        onConfirm={confirmRemoval}
      />
    </div>
  );
}

const GlossaryEntryRow = memo(function GlossaryEntryRow({
  entry,
  position,
  visibleLanguages,
  selected,
  expanded,
  saving,
  categoryOptions,
  sourceLangOptions,
  sourceIssue,
  targetIssue,
  onSelect,
  onToggleExpand,
  onUpdate,
  onRemove,
}: {
  entry: GlossaryEntryDraft;
  position: number;
  visibleLanguages: string[];
  selected: boolean;
  expanded: boolean;
  saving: boolean;
  categoryOptions: DropdownOption[];
  sourceLangOptions: DropdownOption[];
  sourceIssue?: string;
  targetIssue?: string;
  onSelect: (rowId: string) => void;
  onToggleExpand: (rowId: string) => void;
  onUpdate: (rowId: string, patch: Partial<GlossaryEntryDraft>) => void;
  onRemove: (rowId: string) => void;
}) {
  const { t } = useTranslation();
  const keepOriginal = isKeepOriginalEntry(entry);
  const hasDetails = Boolean(entry.source_lang || entry.aliases.length || entry.bidirectional || entry.note);
  const colSpan = 7 + visibleLanguages.length;

  return (
    <Fragment>
      <tr className={selected ? "selected" : ""} data-row-id={entry.rowId}>
        <td className="glossary-entry-select-cell">
          <SelectionCheckbox checked={selected} disabled={saving} label={t("settings.glossary.table.selectRow", { row: position })} onChange={() => onSelect(entry.rowId)} />
        </td>
        <th className="glossary-entry-position-cell" scope="row">{position}</th>
        <td className={sourceIssue ? "invalid" : undefined}>
          <input
            data-field="source"
            maxLength={MAX_GLOSSARY_TERM_LENGTH}
            value={entry.source}
            disabled={saving}
            aria-label={t("settings.glossary.table.sourceAtRow", { row: position })}
            aria-invalid={Boolean(sourceIssue)}
            data-tooltip={sourceIssue}
            onChange={(event) => onUpdate(entry.rowId, { source: event.target.value })}
          />
        </td>
        {visibleLanguages.map((lang, langIndex) => {
          const val = entry.targets[lang] ?? (langIndex === 0 ? (entry.target ?? "") : "");
          return (
            <td key={lang} className={targetIssue ? "invalid" : undefined}>
              <input
                data-field={langIndex === 0 ? "target" : `target-${lang}`}
                maxLength={MAX_GLOSSARY_TERM_LENGTH}
                value={val}
                disabled={saving}
                aria-label={`${t("settings.glossary.table.targetAtRow", { row: position })} (${lang})`}
                aria-invalid={Boolean(targetIssue)}
                placeholder={keepOriginal && !val ? t("settings.glossary.keepOriginal") : undefined}
                data-tooltip={targetIssue}
                onChange={(event) => {
                  const nextTargets = { ...entry.targets };
                  if (event.target.value) nextTargets[lang] = event.target.value;
                  else delete nextTargets[lang];
                  onUpdate(entry.rowId, {
                    targets: nextTargets,
                    target: langIndex === 0 ? null : entry.target,
                  });
                }}
              />
            </td>
          );
        })}
        <td className="glossary-entry-category-cell">
          <DropdownField
            compact
            floating
            floatingLayer="dialog"
            label={t("settings.glossary.table.categoryAtRow", { row: position })}
            value={entry.category}
            options={categoryOptions}
            disabled={saving}
            onChange={(value) => onUpdate(entry.rowId, { category: value as GlossaryEntryDraft["category"] })}
          />
        </td>
        <td className="glossary-entry-toggle-cell">
          <button
            className="settings-switch-button"
            type="button"
            role="switch"
            aria-checked={keepOriginal}
            aria-label={t("settings.glossary.table.keepOriginalAtRow", { row: position })}
            aria-busy={saving || undefined}
            disabled={saving}
            onClick={() => onUpdate(entry.rowId, {
              keep_original: !keepOriginal,
              target: !keepOriginal ? null : (entry.target ?? ""),
            })}
          >
            <span className="switch-track" aria-hidden="true"><span /></span>
          </button>
        </td>
        <td className="glossary-entry-toggle-cell">
          <button
            className="settings-switch-button"
            type="button"
            role="switch"
            aria-checked={entry.case_sensitive}
            aria-label={t("settings.glossary.table.caseSensitiveAtRow", { row: position })}
            aria-busy={saving || undefined}
            disabled={saving}
            onClick={() => onUpdate(entry.rowId, { case_sensitive: !entry.case_sensitive })}
          >
            <span className="switch-track" aria-hidden="true"><span /></span>
          </button>
        </td>
        <td className="glossary-entry-action-cell">
          <div className="glossary-entry-row-actions">
            <button
              className={`api-row-icon-button${hasDetails ? " has-details" : ""}`}
              type="button"
              aria-expanded={expanded}
              aria-label={t("settings.glossary.table.toggleDetails", { row: position })}
              data-tooltip={t("settings.glossary.table.details")}
              disabled={saving}
              onClick={() => onToggleExpand(entry.rowId)}
            >
              {expanded ? <ChevronDown size={15} aria-hidden="true" /> : <ChevronRight size={15} aria-hidden="true" />}
            </button>
            <button
              className="api-row-icon-button api-danger-button"
              type="button"
              aria-label={t("settings.glossary.table.deleteRow", { row: position })}
              data-tooltip={t("common.delete")}
              disabled={saving}
              onClick={() => onRemove(entry.rowId)}
            >
              <Trash2 size={15} aria-hidden="true" />
            </button>
          </div>
        </td>
      </tr>
      {expanded && (
        <tr className="glossary-entry-detail-row">
          <td colSpan={colSpan}>
            <div className="glossary-entry-detail-grid">
              <label className="glossary-detail-field">
                <span>{t("settings.glossary.sourceLanguage")}</span>
                <DropdownField
                  compact
                  floating
                  floatingLayer="dialog"
                  label={t("settings.glossary.sourceLanguage")}
                  value={entry.source_lang ?? ""}
                  options={sourceLangOptions}
                  disabled={saving}
                  onChange={(value) => onUpdate(entry.rowId, { source_lang: value || null })}
                />
              </label>
              <label className="glossary-detail-field">
                <span>{t("settings.glossary.aliasesLabel")}</span>
                <input
                  value={entry.aliases.join(", ")}
                  disabled={saving}
                  placeholder={t("settings.glossary.aliasesPlaceholder")}
                  onChange={(event) => onUpdate(entry.rowId, {
                    aliases: event.target.value.split(",").map((s) => s.trim()).filter(Boolean),
                  })}
                />
              </label>
              <label className="glossary-detail-field">
                <span>{t("settings.glossary.noteLabel")}</span>
                <input
                  maxLength={MAX_GLOSSARY_NOTE_LENGTH}
                  value={entry.note ?? ""}
                  disabled={saving}
                  placeholder={t("settings.glossary.notePlaceholder")}
                  onChange={(event) => onUpdate(entry.rowId, { note: event.target.value || null })}
                />
              </label>
              <div className="glossary-detail-switch">
                <span>{t("settings.glossary.bidirectional")}</span>
                <button
                  className="settings-switch-button"
                  type="button"
                  role="switch"
                  aria-checked={entry.bidirectional}
                  aria-label={t("settings.glossary.bidirectional")}
                  aria-busy={saving || undefined}
                  disabled={saving}
                  onClick={() => onUpdate(entry.rowId, { bidirectional: !entry.bidirectional })}
                >
                  <span className="switch-track" aria-hidden="true"><span /></span>
                </button>
              </div>
            </div>
          </td>
        </tr>
      )}
    </Fragment>
  );
});

function SortableHeader({
  label,
  sortKey,
  activeSortKey,
  direction,
  className,
  onSort,
}: {
  label: string;
  sortKey: GlossaryEntrySortKey;
  activeSortKey: GlossaryEntrySortKey;
  direction: GlossaryEntrySortDirection;
  className?: string;
  onSort: (sortKey: GlossaryEntrySortKey) => void;
}) {
  const active = activeSortKey === sortKey;
  return (
    <th
      className={className}
      scope="col"
      aria-sort={active ? (direction === "asc" ? "ascending" : "descending") : "none"}
    >
      <button type="button" onClick={() => onSort(sortKey)}>
        <span>{label}</span>
        {active && sortKey !== "position" && (
          direction === "asc" ? <ArrowUp size={12} aria-hidden="true" /> : <ArrowDown size={12} aria-hidden="true" />
        )}
      </button>
    </th>
  );
}

function SelectionCheckbox({
  checked,
  indeterminate = false,
  disabled,
  label,
  onChange,
}: {
  checked: boolean;
  indeterminate?: boolean;
  disabled: boolean;
  label: string;
  onChange: () => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <label className="glossary-entry-checkbox-wrap">
      <input
        className="glossary-entry-checkbox"
        ref={ref}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        aria-label={label}
        onChange={onChange}
      />
    </label>
  );
}

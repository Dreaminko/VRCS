import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent as ReactKeyboardEvent, ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, Search } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useDismissibleLayer } from "../hooks/use-dismissible-layer";
import { useDropdownMenu } from "../hooks/use-dropdown-menu";
import { isImeComposingEvent } from "../lib/ime";

export interface DropdownOption {
  value: string;
  label: string;
  labelStyle?: CSSProperties;
  description?: string;
  icon?: ReactNode;
  searchText?: string;
  group?: string;
  disabled?: boolean;
}

const EMPTY_OPTIONS: DropdownOption[] = [];
const EMPTY_NORMALIZED_OPTIONS: NormalizedDropdownOption[] = [];
const DROPDOWN_VIRTUALIZE_THRESHOLD = 40;
const DROPDOWN_VIRTUAL_OVERSCAN = 6;
const DROPDOWN_DEFAULT_VIEWPORT_HEIGHT = 280;

export function DropdownField({ label, value, options, disabled = false, invalid = false, compact = false, floating = false, floatingLayer = "page", floatingWidth, floatingAlign = "start", menuClassName, searchable = false, searchPlaceholder, emptyLabel, createOption, icon, iconOnly = false, placeholder, onOpenChange, onChange }: {
  label: string;
  value: string;
  options: DropdownOption[];
  disabled?: boolean;
  invalid?: boolean;
  compact?: boolean;
  floating?: boolean;
  floatingLayer?: "page" | "dialog";
  floatingWidth?: number;
  floatingAlign?: "start" | "center";
  menuClassName?: string;
  searchable?: boolean;
  searchPlaceholder?: string;
  emptyLabel?: string;
  createOption?: (query: string) => DropdownOption | null;
  icon?: ReactNode;
  iconOnly?: boolean;
  placeholder?: string;
  onOpenChange?: (open: boolean) => void;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [scrollTop, setScrollTop] = useState(0);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const {
    menuRef,
    menuMounted,
    floatingPosition,
    floatingSide,
  } = useDropdownMenu(open, { floating, floatingWidth, floatingAlign, anchorRef: triggerRef, onClose: () => setOpen(false) });
  const searchRef = useRef<HTMLInputElement | null>(null);
  const optionsRef = useRef<HTMLDivElement | null>(null);
  const scrollFrameRef = useRef<number | null>(null);
  const pendingFocusIndexRef = useRef<number | null>(null);
  const focusMenuOnOpenRef = useRef(false);
  const onOpenChangeRef = useRef(onOpenChange);
  const menuId = useId();
  const matched = options.find((option) => option.value === value);
  // With a placeholder, an unmatched value shows placeholder text instead of the first option.
  const resolvedSearchPlaceholder = searchPlaceholder?.trim()
    ? searchPlaceholder
    : t("common.dropdownSearchPlaceholder");
  const resolvedEmptyLabel = emptyLabel?.trim()
    ? emptyLabel
    : t("common.dropdownEmpty");
  const selected = placeholder ? matched : matched ?? options[0];
  const isPlaceholder = !selected && Boolean(placeholder);
  const triggerIcon = icon ?? selected?.icon;
  const shouldRenderMenu = menuMounted && (!floating || floatingPosition !== null);
  const normalizedOptions = useMemo(
    () => (searchable && menuMounted ? normalizeDropdownOptions(options) : EMPTY_NORMALIZED_OPTIONS),
    [menuMounted, options, searchable],
  );
  const filteredOptions = useMemo(() => {
    if (!menuMounted) return EMPTY_OPTIONS;
    return searchable ? filterNormalizedDropdownOptions(normalizedOptions, options, query) : options;
  }, [menuMounted, normalizedOptions, options, query, searchable]);
  const createdOption = menuMounted ? (createOption?.(query) ?? null) : null;
  const visibleOptions = menuMounted
    ? (createdOption && !filteredOptions.some((option) => option.value === createdOption.value)
        ? [...filteredOptions, createdOption]
        : filteredOptions)
    : EMPTY_OPTIONS;
  const virtualized = searchable && menuMounted && visibleOptions.length >= DROPDOWN_VIRTUALIZE_THRESHOLD;

  const itemTops = useMemo(() => {
    if (!virtualized) return null;
    const tops = new Array<number>(visibleOptions.length + 1);
    tops[0] = 0;
    for (let i = 0; i < visibleOptions.length; i += 1) {
      const option = visibleOptions[i];
      const showGroup = Boolean(option.group && option.group !== visibleOptions[i - 1]?.group);
      const height = (option.description ? 48 : 36) + (showGroup ? 26 : 0) + 2;
      tops[i + 1] = tops[i] + height;
    }
    return tops;
  }, [virtualized, visibleOptions]);

  const virtualMetrics = useMemo(() => {
    if (!itemTops || !virtualized) {
      return {
        virtualized: false,
        startIndex: 0,
        endIndex: visibleOptions.length,
        topSpacer: 0,
        bottomSpacer: 0,
      };
    }
    const totalHeight = itemTops[visibleOptions.length];
    const viewportHeight = optionsRef.current?.clientHeight || DROPDOWN_DEFAULT_VIEWPORT_HEIGHT;
    const findIndexAt = (offset: number) => {
      let lo = 0;
      let hi = visibleOptions.length - 1;
      while (lo <= hi) {
        const mid = (lo + hi) >> 1;
        if (itemTops[mid + 1] <= offset) lo = mid + 1;
        else hi = mid - 1;
      }
      return Math.min(lo, visibleOptions.length - 1);
    };
    const firstVisible = findIndexAt(scrollTop);
    const lastVisible = findIndexAt(scrollTop + viewportHeight);
    const startIndex = Math.max(0, firstVisible - DROPDOWN_VIRTUAL_OVERSCAN);
    const endIndex = Math.min(visibleOptions.length, lastVisible + 1 + DROPDOWN_VIRTUAL_OVERSCAN);
    return {
      virtualized: true,
      startIndex,
      endIndex,
      topSpacer: itemTops[startIndex],
      bottomSpacer: Math.max(0, totalHeight - itemTops[endIndex]),
    };
  }, [itemTops, scrollTop, virtualized, visibleOptions.length]);

  const renderedOptions = useMemo(
    () => (virtualMetrics.virtualized
      ? visibleOptions.slice(virtualMetrics.startIndex, virtualMetrics.endIndex)
      : visibleOptions),
    [virtualMetrics.endIndex, virtualMetrics.startIndex, virtualMetrics.virtualized, visibleOptions],
  );

  useDismissibleLayer(open, rootRef, () => setOpen(false), menuRef);

  useEffect(() => {
    onOpenChangeRef.current = onOpenChange;
  }, [onOpenChange]);

  useEffect(() => {
    onOpenChangeRef.current?.(open);
  }, [open]);

  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);

  useEffect(() => {
    if (!menuMounted) setQuery("");
  }, [menuMounted]);

  useEffect(() => {
    pendingFocusIndexRef.current = null;
    setScrollTop(0);
    if (optionsRef.current) optionsRef.current.scrollTop = 0;
  }, [query, menuMounted]);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) {
      window.cancelAnimationFrame(scrollFrameRef.current);
      scrollFrameRef.current = null;
    }
  }, []);

  useLayoutEffect(() => {
    const targetIndex = pendingFocusIndexRef.current;
    if (targetIndex === null || !optionsRef.current) return;
    const node = optionsRef.current.querySelector<HTMLButtonElement>(`[data-option-index="${targetIndex}"]`);
    if (node) {
      pendingFocusIndexRef.current = null;
      node.focus({ preventScroll: true });
    }
  }, [virtualMetrics.endIndex, virtualMetrics.startIndex]);

  const choose = (next: string) => {
    if (visibleOptions.find((option) => option.value === next)?.disabled) return;
    onChange(next);
    setOpen(false);
    requestAnimationFrame(() => triggerRef.current?.focus({ preventScroll: true }));
  };

  useLayoutEffect(() => {
    if (!open || !focusMenuOnOpenRef.current || !menuRef.current) return;
    focusMenuOnOpenRef.current = false;
    if (searchable && searchRef.current) {
      searchRef.current.focus({ preventScroll: true });
      return;
    }
    const current = menuRef.current.querySelector<HTMLElement>('[aria-selected="true"]');
    (current ?? menuRef.current.querySelector<HTMLElement>("button"))?.focus({ preventScroll: true });
  }, [floatingPosition, open, searchable]);

  const closeMenu = () => {
    setOpen(false);
    requestAnimationFrame(() => triggerRef.current?.focus({ preventScroll: true }));
  };

  const handleMenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (isImeComposingEvent(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeMenu();
      return;
    }

    if (event.key === "Tab" && floatingLayer === "dialog") {
      const dialog = triggerRef.current?.closest<HTMLElement>('[role="dialog"]');
      if (!dialog || !triggerRef.current) return;
      const focusable = Array.from(dialog.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), [tabindex]:not([tabindex="-1"])',
      )).filter((element) => element.getClientRects().length > 0 && !element.closest("[inert]"));
      const triggerIndex = focusable.indexOf(triggerRef.current);
      if (triggerIndex < 0 || focusable.length < 2) return;
      event.preventDefault();
      event.stopPropagation();
      const offset = event.shiftKey ? -1 : 1;
      const nextIndex = (triggerIndex + offset + focusable.length) % focusable.length;
      setOpen(false);
      focusable[nextIndex]?.focus({ preventScroll: true });
      return;
    }

    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    if (virtualMetrics.virtualized && itemTops) {
      if (visibleOptions.length === 0) return;
      const activeEl = document.activeElement as HTMLElement | null;
      const activeIdxAttr = activeEl?.dataset?.optionIndex;
      const currentIndex = activeIdxAttr !== undefined ? Number(activeIdxAttr) : -1;
      const step = event.key === "ArrowUp" || event.key === "End" ? -1 : 1;
      let candidate = event.key === "Home"
        ? 0
        : event.key === "End"
          ? visibleOptions.length - 1
          : currentIndex < 0
            ? (event.key === "ArrowUp" ? visibleOptions.length - 1 : 0)
            : (currentIndex + step + visibleOptions.length) % visibleOptions.length;
      let checked = 0;
      while (checked < visibleOptions.length && visibleOptions[candidate]?.disabled) {
        candidate = (candidate + step + visibleOptions.length) % visibleOptions.length;
        checked += 1;
      }
      if (checked >= visibleOptions.length) return;
      event.preventDefault();
      const container = optionsRef.current;
      if (container) {
        const itemTop = itemTops[candidate];
        const itemBottom = itemTops[candidate + 1];
        const viewTop = container.scrollTop;
        const viewHeight = container.clientHeight || DROPDOWN_DEFAULT_VIEWPORT_HEIGHT;
        let nextScrollTop = viewTop;
        if (itemTop < viewTop) nextScrollTop = itemTop;
        else if (itemBottom > viewTop + viewHeight) nextScrollTop = itemBottom - viewHeight;
        if (nextScrollTop !== viewTop) {
          container.scrollTop = nextScrollTop;
          setScrollTop(nextScrollTop);
        }
      }
      pendingFocusIndexRef.current = candidate;
      const existing = optionsRef.current?.querySelector<HTMLButtonElement>(`[data-option-index="${candidate}"]`);
      if (existing) {
        pendingFocusIndexRef.current = null;
        existing.focus({ preventScroll: true });
      }
      return;
    }
    const items = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>(".dropdown-option:not(:disabled)"));
    if (items.length === 0) return;
    event.preventDefault();
    const currentIndex = items.indexOf(document.activeElement as HTMLButtonElement);
    const nextIndex = event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : event.key === "ArrowUp"
          ? (currentIndex <= 0 ? items.length - 1 : currentIndex - 1)
          : (currentIndex + 1) % items.length;
    items[nextIndex]?.focus({ preventScroll: true });
  };

  const optionList = shouldRenderMenu ? (
    <>
      {virtualMetrics.topSpacer > 0 && (
        <div className="dropdown-virtual-spacer" aria-hidden="true" style={{ height: virtualMetrics.topSpacer }} />
      )}
      {renderedOptions.map((option, localIndex) => {
        const index = virtualMetrics.startIndex + localIndex;
        const current = option.value === value;
        const showGroup = Boolean(option.group && option.group !== visibleOptions[index - 1]?.group);
        return (
          <div className="dropdown-option-entry" key={option.value}>
            {showGroup && <div className="dropdown-option-group" role="presentation">{option.group}</div>}
            <button
              className={`dropdown-option ${current ? "selected" : ""}`}
              type="button"
              role="option"
              aria-selected={current}
              data-option-index={index}
              disabled={option.disabled}
              onClick={() => choose(option.value)}
            >
              <span className="dropdown-option-main">
                {option.icon && <span className="dropdown-option-icon" aria-hidden="true">{option.icon}</span>}
                <span className="dropdown-option-copy">
                  <span style={option.labelStyle}>{option.label}</span>
                  {option.description && <small>{option.description}</small>}
                </span>
              </span>
              {current && <Check size={15} />}
            </button>
          </div>
        );
      })}
      {virtualMetrics.bottomSpacer > 0 && (
        <div className="dropdown-virtual-spacer" aria-hidden="true" style={{ height: virtualMetrics.bottomSpacer }} />
      )}
      {!visibleOptions.length && <p className="dropdown-empty">{resolvedEmptyLabel}</p>}
    </>
  ) : null;

  const inDialogLayer = floatingLayer === "dialog" || Boolean(rootRef.current?.closest('[role="dialog"]'));
  const menu = shouldRenderMenu ? (
    <div
      className={`dropdown-menu ${searchable ? "dropdown-menu-searchable" : ""} ${floating ? "dropdown-menu-floating" : ""} ${floating && inDialogLayer ? "dropdown-menu-floating-dialog" : ""} ${compact ? "dropdown-menu-compact" : ""}${menuClassName ? ` ${menuClassName}` : ""}`}
      id={searchable ? undefined : menuId}
      ref={menuRef}
      role={searchable ? undefined : "listbox"}
      aria-label={searchable ? undefined : label}
      aria-hidden={!open}
      inert={!open}
      data-side={floating ? floatingSide : undefined}
      style={floating ? floatingPosition ?? undefined : undefined}
      onKeyDown={handleMenuKeyDown}
    >
      {searchable && (
        <div className="dropdown-search-wrap">
          <Search className="dropdown-search-icon" size={14} aria-hidden="true" />
          <input
            ref={searchRef}
            className="dropdown-search"
            type="search"
            value={query}
            aria-label={resolvedSearchPlaceholder.trim() || label}
            placeholder={resolvedSearchPlaceholder}
            autoComplete="off"
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (isImeComposingEvent(event)) return;
              if (event.key === "Enter") {
                const first = visibleOptions.find((option) => !option.disabled);
                if (!first) return;
                event.preventDefault();
                choose(first.value);
              }
            }}
          />
        </div>
      )}
      {searchable
        ? (
          <div
            ref={optionsRef}
            className="dropdown-options"
            id={menuId}
            role="listbox"
            aria-label={label}
            onScroll={virtualized ? (event) => {
              const target = event.currentTarget;
              if (scrollFrameRef.current !== null) return;
              scrollFrameRef.current = window.requestAnimationFrame(() => {
                scrollFrameRef.current = null;
                setScrollTop(target.scrollTop);
              });
            } : undefined}
          >
            {optionList}
          </div>
        )
        : optionList}
    </div>
  ) : null;

  return (
    <div
      className={`dropdown-field ${compact ? "dropdown-field-compact" : ""} ${iconOnly ? "dropdown-field-icon-only" : ""} ${open ? "open" : ""} ${menuMounted ? "menu-visible" : ""}`}
      ref={rootRef}
      aria-invalid={invalid && !disabled ? "true" : undefined}
      onBlurCapture={(event) => {
        const next = event.relatedTarget as Node | null;
        if (next && !event.currentTarget.contains(next) && !menuRef.current?.contains(next)) {
          setOpen(false);
        }
      }}
      onKeyDownCapture={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.stopPropagation();
        if (isImeComposingEvent(event)) return;
        event.preventDefault();
        closeMenu();
      }}
    >
      <button
        className="dropdown-trigger"
        ref={triggerRef}
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={label}
        onClick={() => setOpen((current) => {
          const next = !current;
          if (next && searchable) focusMenuOnOpenRef.current = true;
          return next;
        })}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown" || event.key === "ArrowUp" || event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            focusMenuOnOpenRef.current = true;
            setOpen(true);
          }
        }}
      >
        {iconOnly ? (triggerIcon && <span className="dropdown-icon" aria-hidden="true">{triggerIcon}</span>) : <>
          {triggerIcon && <span className="dropdown-icon" aria-hidden="true">{triggerIcon}</span>}
          <span className={`dropdown-value${isPlaceholder ? " is-placeholder" : ""}`} style={selected?.labelStyle}>{selected?.label ?? placeholder ?? value}</span>
          <ChevronDown className="dropdown-chevron" size={16} />
        </>}
      </button>
      {menu && (
        floating ? createPortal(menu, document.body) : menu
      )}
    </div>
  );
}

interface NormalizedDropdownOption {
  option: DropdownOption;
  searchText: string;
}

function normalizeSearch(value: string): string {
  return value
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLocaleLowerCase()
    .trim();
}

function normalizeDropdownOptions(options: DropdownOption[]): NormalizedDropdownOption[] {
  return options.map((option) => ({
    option,
    searchText: normalizeSearch(`${option.label} ${option.description ?? ""} ${option.searchText ?? ""} ${option.value}`),
  }));
}

function filterNormalizedDropdownOptions(
  normalizedOptions: readonly NormalizedDropdownOption[],
  options: DropdownOption[],
  query: string,
): DropdownOption[] {
  const normalizedQuery = normalizeSearch(query);
  if (!normalizedQuery) return options;
  return normalizedOptions
    .filter((entry) => entry.searchText.includes(normalizedQuery))
    .map((entry) => entry.option);
}

export function EditableDropdownField({
  label,
  value,
  options,
  disabled = false,
  optionsDisabled = false,
  placeholder,
  commitOnBlur = false,
  floating = true,
  floatingLayer = "page",
  onChange,
}: {
  label: string;
  value: string;
  options: DropdownOption[];
  disabled?: boolean;
  optionsDisabled?: boolean;
  placeholder?: string;
  commitOnBlur?: boolean;
  floating?: boolean;
  floatingLayer?: "page" | "dialog";
  onChange: (value: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [activeValue, setActiveValue] = useState<string | null>(null);
  const [draftValue, setDraftValue] = useState(value);
  const submittedValueRef = useRef(value);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const controlRef = useRef<HTMLDivElement | null>(null);
  const { menuRef, menuMounted, floatingPosition, floatingSide } = useDropdownMenu(open, {
    floating,
    anchorRef: controlRef,
    onClose: () => setOpen(false),
  });
  const menuId = useId();
  const listDisabled = disabled || optionsDisabled || options.length === 0;
  const shouldRenderMenu = menuMounted && (!floating || floatingPosition !== null);
  const normalizedOptions = useMemo(
    () => (options.length ? normalizeDropdownOptions(options) : EMPTY_NORMALIZED_OPTIONS),
    [options],
  );
  const visibleOptions = useMemo(
    () => filterNormalizedDropdownOptions(normalizedOptions, options, query),
    [normalizedOptions, options, query],
  );
  const activeIndex = visibleOptions.findIndex((option) => option.value === activeValue);
  const activeId = open && activeIndex >= 0 ? `${menuId}-option-${activeIndex}` : undefined;

  const closeMenu = () => {
    setOpen(false);
    setActiveValue(null);
  };

  useEffect(() => {
    setDraftValue(value);
    submittedValueRef.current = value;
  }, [value]);

  useDismissibleLayer(open, rootRef, closeMenu, menuRef);

  useEffect(() => {
    if (listDisabled || !visibleOptions.length) closeMenu();
  }, [listDisabled, visibleOptions.length]);

  useLayoutEffect(() => {
    if (activeId) document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
  }, [activeId, floatingPosition]);

  const choose = (next: string) => {
    setDraftValue(next);
    submittedValueRef.current = next;
    onChange(next);
    closeMenu();
    inputRef.current?.focus({ preventScroll: true });
  };

  const menu = shouldRenderMenu ? (
    <div
      className={`dropdown-menu editable-dropdown-menu ${floating ? "dropdown-menu-floating" : ""} ${floating && floatingLayer === "dialog" ? "dropdown-menu-floating-dialog" : ""}`}
      id={menuId}
      ref={menuRef}
      role="listbox"
      aria-label={label}
      aria-hidden={!open}
      inert={!open}
      data-side={floating ? floatingSide : undefined}
      style={floating ? floatingPosition ?? undefined : undefined}
    >
      {visibleOptions.map((option, index) => {
        const current = option.value === value;
        return (
          <button
            className={`dropdown-option ${current ? "selected" : ""}`}
            id={`${menuId}-option-${index}`}
            key={option.value}
            type="button"
            role="option"
            tabIndex={-1}
            aria-selected={current}
            data-active={index === activeIndex ? "true" : undefined}
            onMouseDown={(event) => {
              if (event.button === 0) event.preventDefault();
            }}
            onClick={() => choose(option.value)}
          >
            <span className="dropdown-option-copy">
              <span>{option.label}</span>
              {option.description && <small>{option.description}</small>}
            </span>
            {current && <Check size={15} />}
          </button>
        );
      })}
    </div>
  ) : null;

  return (
    <div
      className={`dropdown-field editable-dropdown-field ${open ? "open" : ""} ${menuMounted ? "menu-visible" : ""}`}
      ref={rootRef}
      onBlur={(event) => {
        if (event.currentTarget.contains(event.relatedTarget)) return;
        if (menuRef.current?.contains(event.relatedTarget)) return;
        closeMenu();
        if (!commitOnBlur) return;
        if (draftValue === submittedValueRef.current) return;
        submittedValueRef.current = draftValue;
        onChange(draftValue);
      }}
      onKeyDownCapture={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.stopPropagation();
        if (isImeComposingEvent(event)) return;
        event.preventDefault();
        closeMenu();
      }}
    >
      <div className="editable-dropdown-control" ref={controlRef}>
        <input
          ref={inputRef}
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={open}
          aria-controls={menuId}
          aria-activedescendant={activeId}
          aria-label={label}
          value={commitOnBlur ? draftValue : value}
          placeholder={placeholder}
          disabled={disabled}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => {
            const next = event.target.value;
            setDraftValue(next);
            setQuery(next);
            setActiveValue(null);
            setOpen(!listDisabled && filterNormalizedDropdownOptions(normalizedOptions, options, next).length > 0);
            if (!commitOnBlur) onChange(next);
          }}
          onKeyDown={(event) => {
            if (isImeComposingEvent(event)) return;
            if ((event.key === "ArrowDown" || event.key === "ArrowUp") && !listDisabled && visibleOptions.length) {
              event.preventDefault();
              const current = open ? activeIndex : -1;
              const next = event.key === "ArrowDown"
                ? (current + 1) % visibleOptions.length
                : (current < 0 ? visibleOptions.length - 1 : (current - 1 + visibleOptions.length) % visibleOptions.length);
              setActiveValue(visibleOptions[next].value);
              setOpen(true);
            } else if (event.key === "Enter" && open && activeIndex >= 0) {
              event.preventDefault();
              choose(visibleOptions[activeIndex].value);
            } else if (commitOnBlur && event.key === "Enter") {
              event.preventDefault();
              event.currentTarget.blur();
            }
          }}
        />
        <button
          className="editable-dropdown-toggle"
          type="button"
          disabled={listDisabled}
          aria-label={label}
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-controls={menuId}
          onClick={() => {
            setQuery("");
            setActiveValue(null);
            setOpen((current) => !current);
            inputRef.current?.focus({ preventScroll: true });
          }}
        >
          <ChevronDown className="dropdown-chevron" size={16} />
        </button>
      </div>
      {menu && (
        floating ? createPortal(menu, document.body) : menu
      )}
    </div>
  );
}

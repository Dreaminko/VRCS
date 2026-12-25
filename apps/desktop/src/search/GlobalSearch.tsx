import { useCallback, useEffect, useRef, useState, type ComponentType, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Search, X } from "lucide-react";

import type { Page } from "../shared/protocol/lookup";
import type { ConversationSummary } from "../conversations/conversations";
import type { DictionaryEntry } from "../dictionary/types";
import type { SettingsCategory } from "../settings/settings-types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { FeatureSettings } from "../settings/types";
import { createLazyModuleLoader } from "../shared/lazy-module";
import { isImeComposingEvent } from "../shared/lib/ime";
import { mergePendingGlobalSearchOptions, resolveGlobalSearchShortcut } from "./global-search-activation";
import type { GlobalSearchOpenOptions, QuickActionId } from "./types";

export interface GlobalSearchProps {
  enabled: boolean;
  coreReady: boolean;
  page: Page;
  features?: FeatureSettings;
  conversations?: ConversationSummary[];
  selectedConversationId?: string;
  learningAvailable: boolean;
  openSearchRef?: RefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  onSelectConversation: (conversationId: string) => void;
  onSelectSubtitle: (conversationId: string, subtitleId: number) => void;
  onSelectLearningItem: (itemId: number) => void;
  onSelectPage?: (page: Page) => void;
  onSelectSettings: (category: SettingsCategory, apiTab?: ApiSettingsTab, highlightText?: string) => void;
  onQuickAction: (action: QuickActionId) => void;
  onCollectDictionaryEntry?: (entry: DictionaryEntry) => Promise<void>;
}

type LoadedPopoverComponent = ComponentType<GlobalSearchProps & {
  initialOpenOptions?: GlobalSearchOpenOptions | null;
}>;

const loadGlobalSearchPopover = createLazyModuleLoader(() => import("./GlobalSearchPopover"));

export function GlobalSearch(props: GlobalSearchProps) {
  const {
    enabled,
    page,
    selectedConversationId,
    learningAvailable,
    openSearchRef,
  } = props;
  const { t } = useTranslation();
  const [LoadedPopover, setLoadedPopover] = useState<LoadedPopoverComponent | null>(null);
  const [draftQuery, setDraftQuery] = useState("");
  const draftQueryRef = useRef("");
  const inputRef = useRef<HTMLInputElement>(null);
  const mountedRef = useRef(true);
  const pendingOptionsRef = useRef<GlobalSearchOpenOptions | null>(null);
  const cancelledRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // Warm the popover chunk while idle (or on hover) and mount it closed before the user clicks,
  // avoiding a mid-transition DOM swap when the search bar expands.
  const preloadPopover = useCallback(() => {
    if (LoadedPopover) return;
    void loadGlobalSearchPopover()
      .then(({ GlobalSearchPopover }) => {
        if (!mountedRef.current) return;
        setLoadedPopover(() => GlobalSearchPopover);
      })
      .catch(() => {
        // Loader clears cached promise so later activation retries cleanly.
      });
  }, [LoadedPopover]);

  useEffect(() => {
    if (!enabled || LoadedPopover) return;
    const win = window as Window & {
      requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number;
      cancelIdleCallback?: (id: number) => void;
    };
    if (typeof win.requestIdleCallback === "function") {
      const id = win.requestIdleCallback(() => preloadPopover(), { timeout: 1200 });
      return () => win.cancelIdleCallback?.(id);
    }
    const timer = window.setTimeout(() => preloadPopover(), 400);
    return () => window.clearTimeout(timer);
  }, [LoadedPopover, enabled, preloadPopover]);

  const activateSearch = useCallback((options?: GlobalSearchOpenOptions) => {
    cancelledRef.current = false;
    pendingOptionsRef.current = mergePendingGlobalSearchOptions(
      pendingOptionsRef.current,
      options,
      draftQueryRef.current,
    );
    if (options?.query !== undefined) {
      draftQueryRef.current = options.query;
      setDraftQuery(options.query);
    }
    void loadGlobalSearchPopover()
      .then(({ GlobalSearchPopover }) => {
        if (!mountedRef.current) return;
        setLoadedPopover(() => GlobalSearchPopover);
      })
      .catch(() => {
        // Loader already cleared its cached promise so subsequent activation retries cleanly.
      });
  }, []);

  useEffect(() => {
    if (!openSearchRef || LoadedPopover) return;
    openSearchRef.current = activateSearch;
    return () => {
      if (openSearchRef.current === activateSearch) {
        openSearchRef.current = null;
      }
    };
  }, [LoadedPopover, activateSearch, openSearchRef]);

  useEffect(() => {
    if (!enabled || LoadedPopover) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const options = resolveGlobalSearchShortcut(event, {
        page,
        learningAvailable,
        selectedConversationId,
      });
      if (!options) return;
      event.preventDefault();
      activateSearch(options);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [LoadedPopover, activateSearch, enabled, learningAvailable, page, selectedConversationId]);

  if (LoadedPopover) {
    return (
      <LoadedPopover
        {...props}
        initialOpenOptions={cancelledRef.current ? null : pendingOptionsRef.current}
      />
    );
  }

  const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
  const shortcutLabel = isMac ? "⌘K" : "Ctrl K";

  return (
    <div
      className={`global-search-bar${draftQuery.trim().length > 0 ? " has-state" : ""}`}
      onPointerEnter={preloadPopover}
      onKeyDown={(event) => {
        if (event.defaultPrevented || isImeComposingEvent(event)) return;
        if (event.key === "Escape") {
          event.preventDefault();
          cancelledRef.current = true;
          pendingOptionsRef.current = null;
          draftQueryRef.current = "";
          setDraftQuery("");
          inputRef.current?.blur();
        }
      }}
    >
      <Search className="global-search-bar-icon" size={14} aria-hidden="true" />
      <input
        ref={inputRef}
        type="search"
        value={draftQuery}
        aria-label={t("globalSearch.openLabel", { shortcut: shortcutLabel })}
        aria-expanded={false}
        placeholder={t("globalSearch.triggerPlaceholder")}
        onFocus={() => activateSearch()}
        onPointerDown={() => activateSearch()}
        onChange={(event) => {
          const value = event.target.value;
          draftQueryRef.current = value;
          setDraftQuery(value);
          activateSearch({ query: value });
        }}
      />
      {draftQuery && (
        <button
          type="button"
          className="global-search-bar-clear"
          aria-label={t("conversations.clearSearch")}
          onClick={() => {
            draftQueryRef.current = "";
            setDraftQuery("");
            if (pendingOptionsRef.current) {
              pendingOptionsRef.current = { ...pendingOptionsRef.current, query: "" };
            }
            inputRef.current?.focus();
          }}
        >
          <X size={13} />
        </button>
      )}
      {!draftQuery && (
        <kbd className="global-search-trigger-kbd" aria-hidden="true">{shortcutLabel}</kbd>
      )}
    </div>
  );
}

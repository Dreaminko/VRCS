import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  Filter,
  Languages,
  Maximize2,
  MessageSquare,
  Mic,
  Minimize2,
  Monitor,
  Rows3,
  ScrollText,
  SlidersHorizontal,
  Volume2,
} from "lucide-react";

import {
  COMPACT_FONT_MAX,
  COMPACT_FONT_MIN,
  normalizeCompactFontSize,
} from "../prefs.ts";
import {
  currentPresetLabel,
  hasActiveFilterCustomization,
  langLabel,
  resolveTopStatusPill,
} from "../helpers.ts";
import type {
  ActivePanel,
  CaptureStateSnapshot,
  ConnectionStatus,
  HostConfig,
  LanDisplayPrefs,
  TranslationStateSnapshot,
} from "../types.ts";

export interface TopbarProps {
  landscapeMode: boolean;
  compactHeaderIdle: boolean;
  compactChatboxOpen: boolean;
  compactFontOpen: boolean;
  filterMenuOpen: boolean;
  keepAwake: boolean;
  activePanel: ActivePanel;
  connection: ConnectionStatus;
  captureState: CaptureStateSnapshot;
  hostConfig: HostConfig;
  translationState: TranslationStateSnapshot | null;
  prefs: LanDisplayPrefs;
  activeTargetLanguages: string[];
  onEnterLandscape: () => void;
  onExitLandscape: () => void;
  onToggleCompactChatbox: () => void;
  onToggleCompactScroll: () => void;
  onToggleCompactFont: () => void;
  onCloseCompactFont: () => void;
  onStepCompactFont: (delta: number) => void;
  onToggleAwake: () => void;
  onOpenPanel: (panel: "view" | "translation") => void;
  onToggleFilterMenu: () => void;
  onCloseFilterMenu: () => void;
  onTogglePref: (key: "showSpeaker" | "showMic" | "showChatbox") => void;
  onFilterLang: (lang: string) => void;
  onResetFilters: () => void;
}

export function Topbar({
  landscapeMode,
  compactHeaderIdle,
  compactChatboxOpen,
  compactFontOpen,
  filterMenuOpen,
  keepAwake,
  activePanel,
  connection,
  captureState,
  hostConfig,
  translationState,
  prefs,
  activeTargetLanguages,
  onEnterLandscape,
  onExitLandscape,
  onToggleCompactChatbox,
  onToggleCompactScroll,
  onToggleCompactFont,
  onCloseCompactFont,
  onStepCompactFont,
  onToggleAwake,
  onOpenPanel,
  onToggleFilterMenu,
  onCloseFilterMenu,
  onTogglePref,
  onFilterLang,
  onResetFilters,
}: TopbarProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage || i18n.language || "en-US";
  const compactFontRef = useRef<HTMLDivElement | null>(null);
  const filterAnchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!compactFontOpen && !filterMenuOpen) return;
    const onDocClick = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (compactFontOpen && compactFontRef.current && target && !compactFontRef.current.contains(target)) {
        onCloseCompactFont();
      }
      if (filterMenuOpen && filterAnchorRef.current && target && !filterAnchorRef.current.contains(target)) {
        onCloseFilterMenu();
      }
    };
    document.addEventListener("click", onDocClick);
    return () => document.removeEventListener("click", onDocClick);
  }, [compactFontOpen, filterMenuOpen, onCloseCompactFont, onCloseFilterMenu]);

  const perms = hostConfig.effective_permissions;
  const canChat = Boolean(perms.allow_chatbox_send);
  const canTrans = Boolean(perms.allow_translation_control);
  const status = resolveTopStatusPill(connection, captureState, t);

  if (landscapeMode) {
    const isFit = prefs.compactScrollMode !== "scroll";
    const modeTitle = isFit ? t("lanDisplay.compactModeScroll") : t("lanDisplay.compactModeFit");
    const cSize = normalizeCompactFontSize(prefs.compactFontSize);

    return (
      <header
        className={`topbar is-compact-topbar${compactHeaderIdle ? " is-idle" : ""}`}
        id="topbar"
      >
        <div className="compact-header">
          <div className="compact-header-leading">
            <div className={`compact-status ${status.cls}`}>
              <i aria-hidden="true" />
              <span>{status.text}</span>
            </div>
          </div>
          <div className="compact-window-actions">
            {canChat && (
              <button
                type="button"
                className={`compact-action-btn${compactChatboxOpen ? " active" : ""}`}
                aria-expanded={compactChatboxOpen}
                data-action="toggle-compact-chatbox"
                title={t("lanDisplay.composerPlaceholder")}
                aria-label={t("lanDisplay.composerPlaceholder")}
                onClick={onToggleCompactChatbox}
              >
                <MessageSquare aria-hidden="true" />
              </button>
            )}
            <button
              type="button"
              className={`compact-action-btn${!isFit ? " active" : ""}`}
              data-action="toggle-compact-scroll"
              title={modeTitle}
              aria-label={modeTitle}
              onClick={onToggleCompactScroll}
            >
              {isFit ? <Rows3 aria-hidden="true" /> : <ScrollText aria-hidden="true" />}
            </button>
            <div className="compact-font-control" id="compact-font-control" ref={compactFontRef}>
              <button
                type="button"
                className="compact-action-btn"
                aria-expanded={compactFontOpen}
                data-action="toggle-compact-font"
                title={t("lanDisplay.compactFontSize")}
                aria-label={t("lanDisplay.compactFontSize")}
                onClick={onToggleCompactFont}
              >
                Aa
              </button>
              {compactFontOpen && (
                <div
                  className="compact-font-menu"
                  role="dialog"
                  aria-label={t("lanDisplay.compactFontSize")}
                >
                  <div className="compact-font-stepper">
                    <button
                      type="button"
                      className="compact-font-step-btn"
                      data-action="step-compact-font"
                      data-delta="-2"
                      disabled={cSize <= COMPACT_FONT_MIN}
                      onClick={() => onStepCompactFont(-2)}
                    >
                      −
                    </button>
                    <span className="compact-font-value">
                      {cSize}
                      <small>px</small>
                    </span>
                    <button
                      type="button"
                      className="compact-font-step-btn"
                      data-action="step-compact-font"
                      data-delta="2"
                      disabled={cSize >= COMPACT_FONT_MAX}
                      onClick={() => onStepCompactFont(2)}
                    >
                      +
                    </button>
                  </div>
                </div>
              )}
            </div>
            <button
              type="button"
              className={`compact-action-btn${keepAwake ? " active" : ""}`}
              data-action="toggle-awake"
              title={t("lanDisplay.keepAwake")}
              aria-label={t("lanDisplay.keepAwake")}
              onClick={onToggleAwake}
            >
              <Monitor aria-hidden="true" />
            </button>
            <button
              type="button"
              className="compact-action-btn compact-exit-btn"
              data-action="exit-landscape"
              title={t("lanDisplay.exitLandscapeBtn")}
              aria-label={t("lanDisplay.exitLandscapeBtn")}
              onClick={onExitLandscape}
            >
              <Minimize2 aria-hidden="true" />
            </button>
          </div>
        </div>
      </header>
    );
  }

  const filterCustomized = hasActiveFilterCustomization(activeTargetLanguages, hostConfig, prefs);
  const hasAnySourceToggle =
    hostConfig.include_speaker || hostConfig.include_microphone || hostConfig.include_chatbox;

  return (
    <header className="topbar" id="topbar">
      <div className="topbar-inner">
        <div className="topbar-main">
          <div className="brand-status">
            <img className="brand-logo" src="/assets/icon.svg" alt="VRCS" />
            <span className={`conn-pill ${status.cls}`}>
              <span className="conn-dot" />
              <span>{status.text}</span>
            </span>
            {keepAwake && (
              <span className="awake-indicator" title={t("lanDisplay.keepAwake")}>
                <Monitor aria-hidden="true" />
              </span>
            )}
          </div>
          <div className="topbar-actions">
            {translationState && (
              <button
                type="button"
                className={`preset-trigger${canTrans ? "" : " readonly"}${activePanel === "translation" ? " active" : ""}`}
                data-action={canTrans ? "open-panel" : undefined}
                data-panel={canTrans ? "translation" : undefined}
                aria-label={t("lanDisplay.transDrawerTitle")}
                onClick={canTrans ? () => onOpenPanel("translation") : undefined}
              >
                <Languages aria-hidden="true" />
                <span className="preset-trigger-text">
                  {currentPresetLabel(translationState, t)}
                </span>
                {canTrans && (
                  <span className="preset-chevron">
                    <ChevronDown aria-hidden="true" />
                  </span>
                )}
              </button>
            )}
            <div className="filter-anchor" id="filter-anchor" ref={filterAnchorRef}>
              <button
                type="button"
                className={`icon-btn${filterMenuOpen ? " active" : ""}`}
                aria-expanded={filterMenuOpen}
                data-action="toggle-filter-menu"
                aria-label={t("lanDisplay.filterToggleLabel")}
                onClick={onToggleFilterMenu}
              >
                <Filter aria-hidden="true" />
                {filterCustomized && <span className="icon-btn-dot" aria-hidden="true" />}
              </button>
              {filterMenuOpen && (
                <div
                  className="filter-popover"
                  role="dialog"
                  aria-label={t("lanDisplay.filterToggleLabel")}
                >
                  {hasAnySourceToggle && (
                    <div className="filter-group">
                      <div className="filter-group-head">
                        <span>{t("lanDisplay.sourceFilter")}</span>
                        {filterCustomized && (
                          <button
                            type="button"
                            className="filter-reset-link"
                            data-action="reset-filters"
                            onClick={onResetFilters}
                          >
                            {t("lanDisplay.clearFiltersBtn")}
                          </button>
                        )}
                      </div>
                      <div className="filter-chips">
                        {hostConfig.include_speaker && (
                          <button
                            type="button"
                            className={`chip-btn${prefs.showSpeaker ? " active" : ""}`}
                            data-action="toggle-pref"
                            data-key="showSpeaker"
                            onClick={() => onTogglePref("showSpeaker")}
                          >
                            <Volume2 aria-hidden="true" />
                            <span>{t("lanDisplay.srcSpeaker")}</span>
                          </button>
                        )}
                        {hostConfig.include_microphone && (
                          <button
                            type="button"
                            className={`chip-btn${prefs.showMic ? " active" : ""}`}
                            data-action="toggle-pref"
                            data-key="showMic"
                            onClick={() => onTogglePref("showMic")}
                          >
                            <Mic aria-hidden="true" />
                            <span>{t("lanDisplay.srcMic")}</span>
                          </button>
                        )}
                        {hostConfig.include_chatbox && (
                          <button
                            type="button"
                            className={`chip-btn${prefs.showChatbox ? " active" : ""}`}
                            data-action="toggle-pref"
                            data-key="showChatbox"
                            onClick={() => onTogglePref("showChatbox")}
                          >
                            <MessageSquare aria-hidden="true" />
                            <span>{t("lanDisplay.srcChatbox")}</span>
                          </button>
                        )}
                      </div>
                    </div>
                  )}
                  {activeTargetLanguages.length > 1 && (
                    <div className="filter-group">
                      <div className="filter-group-head">
                        <span>{t("lanDisplay.langFilterTitle")}</span>
                        {!hasAnySourceToggle && filterCustomized && (
                          <button
                            type="button"
                            className="filter-reset-link"
                            data-action="reset-filters"
                            onClick={onResetFilters}
                          >
                            {t("lanDisplay.clearFiltersBtn")}
                          </button>
                        )}
                      </div>
                      <div className="filter-chips">
                        <button
                          type="button"
                          className={`chip-btn${prefs.targetFilter === "all" ? " active" : ""}`}
                          data-action="filter-lang"
                          data-lang="all"
                          onClick={() => onFilterLang("all")}
                        >
                          {t("lanDisplay.langAll")}
                        </button>
                        {activeTargetLanguages.map((code) => (
                          <button
                            key={code}
                            type="button"
                            className={`chip-btn${prefs.targetFilter === code ? " active" : ""}`}
                            data-action="filter-lang"
                            data-lang={code}
                            onClick={() => onFilterLang(code)}
                          >
                            {langLabel(code, locale)}
                          </button>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
            <button
              type="button"
              className="icon-btn"
              data-action="enter-landscape"
              title={t("lanDisplay.enterLandscapeBtn")}
              aria-label={t("lanDisplay.enterLandscapeBtn")}
              onClick={onEnterLandscape}
            >
              <Maximize2 aria-hidden="true" />
            </button>
            <button
              type="button"
              className={`icon-btn${activePanel === "view" ? " active" : ""}`}
              data-action="open-panel"
              data-panel="view"
              aria-label={t("lanDisplay.viewDrawerTitle")}
              onClick={() => onOpenPanel("view")}
            >
              <SlidersHorizontal aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </header>
  );
}

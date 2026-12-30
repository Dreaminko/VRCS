import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  AudioLines,
  BookOpenText,
  GraduationCap,
  Info,
  Layers3,
  ScanEye,
  KeyRound,
  Languages,
  Link,
  SlidersHorizontal,
  Volume2,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { useFloatingLayer } from "../../shared/hooks/use-floating-layer";
import { INTERFACE_LAYOUT_CHANGE_EVENT } from "../../shared/interface-scale";
import type { SettingsCategory } from "../settings-types";
import { useSettingsTabReorder } from "../hooks/useSettingsTabReorder";

export function SettingsTabBar({
  activeCategory,
  visibleCategories,
  onChange,
}: {
  activeCategory: SettingsCategory;
  visibleCategories: SettingsCategory[];
  onChange: (category: SettingsCategory) => void;
}) {
  const { t } = useTranslation();
  const reorder = useSettingsTabReorder();
  const [tooltip, setTooltip] = useState<{ anchor: HTMLButtonElement; label: string; keyboard: boolean } | null>(null);
  const tooltipRef = useRef<HTMLDivElement>(null);
  const hideTooltip = useCallback(() => setTooltip(null), []);
  const showTooltip = (target: HTMLButtonElement, label: string, keyboard = false) => {
    if (reorder.editing) return;
    setTooltip({ anchor: target, label, keyboard });
  };

  useEffect(() => {
    if (reorder.editing) hideTooltip();
  }, [hideTooltip, reorder.editing]);

  const tooltipFloating = useFloatingLayer({
    open: Boolean(tooltip),
    onClose: hideTooltip,
    anchor: tooltip?.anchor ?? null,
    placement: "bottom",
    fallbackPlacements: ["top"],
    offset: 13,
    margin: 12,
    viewportInsets: false,
    dismiss: {
      enabled: Boolean(tooltip),
      ancestorScroll: true,
      escapeKey: true,
      outsidePress: false,
    },
    onLayoutChange: hideTooltip,
  });

  useLayoutEffect(() => {
    tooltipFloating.refs.setFloating(tooltip ? tooltipRef.current : null);
  }, [tooltip, tooltipFloating.refs]);

  const categories = [
    { id: "system", label: t("settings.categories.system"), icon: <SlidersHorizontal size={18} /> },
    { id: "audio", label: t("settings.categories.audio"), icon: <Volume2 size={18} /> },
    { id: "recognition", label: t("settings.categories.recognition"), icon: <AudioLines size={18} /> },
    { id: "translation", label: t("settings.categories.translation"), icon: <Languages size={18} /> },
    { id: "vr_overlay", label: t("settings.categories.vrOverlay"), icon: <Layers3 size={18} /> },
    { id: "vision", label: t("settings.categories.vision"), icon: <ScanEye size={18} /> },
    { id: "glossary", label: t("settings.categories.glossary"), icon: <BookOpenText size={18} /> },
    { id: "api", label: t("settings.categories.api"), icon: <KeyRound size={18} /> },
    { id: "learning", label: t("settings.categories.learning"), icon: <GraduationCap size={18} /> },
    { id: "connections", label: t("settings.categories.connections"), icon: <Link size={18} /> },
    { id: "about", label: t("settings.categories.about"), icon: <Info size={18} /> },
  ] satisfies Array<{ id: SettingsCategory; label: string; icon: ReactNode }>;
  const visibleTabs = reorder.order.flatMap(id => {
    const category = categories.find(category => category.id === id);
    return category && visibleCategories.includes(id) ? [category] : [];
  });
  const visibleLabelsKey = visibleTabs.map(tab => `${tab.id}:${tab.label}`).join("\0");

  useLayoutEffect(() => {
    const bar = reorder.tabbarRef.current;
    if (!bar) return;

    const syncActiveWidths = () => {
      const tabs = [...bar.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
      const measured = tabs.map(tab => {
        const label = tab.querySelector<HTMLElement>(".settings-tab-label");
        const naturalWidth = label ? Math.ceil(label.scrollWidth) : 0;
        if (label) {
          label.dataset.overflow = naturalWidth > 128 ? "true" : "false";
        }
        const clampedWidth = Math.min(128, naturalWidth);
        const rawWidth = Math.max(126, 13 + 20 + 8 + clampedWidth + 15);
        return { tab, rawWidth };
      });

      const baselineWidth = Math.min(
        136,
        measured.reduce((max, item) => Math.max(max, item.rawWidth), 126),
      );

      for (const { tab, rawWidth } of measured) {
        const target = Math.max(baselineWidth, rawWidth);
        const activeWidth = target % 2 === 0 ? target : target + 1;
        tab.style.setProperty("--settings-tab-active-width", `${activeWidth}px`);
      }
    };

    syncActiveWidths();

    const observer = typeof ResizeObserver === "function"
      ? new ResizeObserver(syncActiveWidths)
      : null;
    if (observer) {
      for (const label of bar.querySelectorAll<HTMLElement>(".settings-tab-label")) {
        observer.observe(label);
      }
    }
    window.addEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, syncActiveWidths);
    let cancelled = false;
    void document.fonts?.ready.then(() => {
      if (!cancelled) syncActiveWidths();
    });

    return () => {
      cancelled = true;
      observer?.disconnect();
      window.removeEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, syncActiveWidths);
    };
  }, [reorder.tabbarRef, visibleLabelsKey]);

  return (
    <div className="settings-tabbar-container">
      <div className="settings-tabbar-wrap" ref={reorder.scrollRef}>
        <div className={`settings-tabbar${reorder.editing ? " settings-tabbar-reordering" : ""}`} ref={reorder.tabbarRef}
          role="tablist" aria-label={t("settings.categories.label")}>
          {visibleTabs.map((category, index) => {
            const active = activeCategory === category.id;
            return (
              <button
                key={category.id}
                id={`settings-tab-${category.id}`}
                className={`${active ? "active" : ""}${reorder.dragging === category.id ? " settings-tab-dragging" : ""}`}
                data-settings-category={category.id}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls={`settings-panel-${category.id}`}
                aria-label={category.label}
                tabIndex={active ? 0 : -1}
                onPointerDown={(event) => { hideTooltip(); reorder.onPointerDown(category.id, event); }}
                onContextMenu={(event) => event.preventDefault()}
                onDragStart={(event) => event.preventDefault()}
                onPointerEnter={(event) => {
                  if (event.pointerType !== "touch") showTooltip(event.currentTarget, category.label);
                }}
                onPointerLeave={hideTooltip}
                onFocus={(event) => {
                  if (event.currentTarget.matches(":focus-visible")) showTooltip(event.currentTarget, category.label, true);
                }}
                onBlur={hideTooltip}
                onKeyDown={(event) => {
                  if (reorder.editing || event.altKey) return;
                  let nextIndex: number;
                  switch (event.key) {
                    case "Escape": hideTooltip(); return;
                    case "ArrowRight": nextIndex = (index + 1) % visibleTabs.length; break;
                    case "ArrowLeft": nextIndex = (index - 1 + visibleTabs.length) % visibleTabs.length; break;
                    case "Home": nextIndex = 0; break;
                    case "End": nextIndex = visibleTabs.length - 1; break;
                    default: return;
                  }
                  event.preventDefault();
                  onChange(visibleTabs[nextIndex].id);
                  event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>("button")[nextIndex]?.focus();
                }}
                onClick={(event) => {
                  hideTooltip();
                  if (reorder.suppressClick()) { event.preventDefault(); return; }
                  onChange(category.id);
                }}
              >
                <span className="settings-tab-icon" aria-hidden="true">{category.icon}</span>
                <span className="settings-tab-label">{category.label}</span>
              </button>
            );
          })}
        </div>
      </div>
      {tooltip && (() => {
        const anchorRect = tooltip.anchor.getBoundingClientRect();
        const anchorCenterX = anchorRect.left + anchorRect.width / 2;
        const tooltipWidth = tooltipRef.current?.offsetWidth ?? 0;
        const rawArrowLeft = tooltipFloating.isPositioned ? anchorCenterX - tooltipFloating.x : tooltipWidth / 2;
        const arrowLeft = tooltipWidth > 0
          ? Math.max(12, Math.min(rawArrowLeft, tooltipWidth - 12))
          : rawArrowLeft;
        return createPortal(
          <div
            ref={tooltipRef}
            {...tooltipFloating.getFloatingProps({
              className: `settings-tab-tooltip${tooltip.keyboard ? " keyboard" : ""}`,
              role: "tooltip",
              "aria-hidden": true,
              style: {
                ...tooltipFloating.positionStyle,
                maxWidth: Math.min(220, (typeof window === "undefined" ? 800 : window.innerWidth) - 24),
                "--tooltip-arrow-left": `${Math.round(arrowLeft)}px`,
              } as CSSProperties,
            })}
          >
            {tooltip.label}
          </div>,
          document.body,
        );
      })()}
    </div>
  );
}

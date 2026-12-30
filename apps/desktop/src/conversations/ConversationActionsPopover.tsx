import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, KeyboardEvent as ReactKeyboardEvent } from "react";
import { createPortal } from "react-dom";
import { safePolygon, useHover, useInteractions } from "@floating-ui/react";
import {
  ChevronRight,
  Download,
  FileJson,
  FileText,
  LoaderCircle,
  MessageSquareText,
  Pencil,
  RotateCcw,
  Settings2,
  Shapes,
  Sparkles,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { createPointVirtualElement, useFloatingLayer } from "../shared/hooks/use-floating-layer";
import type { ConversationExportFormat } from "./conversation-export";
import { CONVERSATION_ICON_KEYS } from "./conversations";
import type { ConversationIcon, ConversationSummary } from "./conversations";
import { ConversationIconView } from "./ConversationSidebarItems";
import { InlineAlert } from "../shared/ui/InlineAlert";

const EXPORT_SUBMENU_CLOSE_DELAY_MS = 140;

export type ConversationActionsPosition = {
  x: number;
  y: number;
};

export function conversationActionsPosition(
  clientX: number,
  clientY: number,
): ConversationActionsPosition {
  return { x: clientX, y: clientY };
}

function topLevelButtons(container: HTMLElement): HTMLButtonElement[] {
  return [...container.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")]
    .filter((button) => !button.closest(".conversation-export-submenu"));
}

function movePopoverFocus(
  event: ReactKeyboardEvent<HTMLDivElement>,
  choosingIcon: boolean,
) {
  if ((event.target as HTMLElement | null)?.closest(".conversation-export-submenu")) {
    return;
  }
  const buttons = topLevelButtons(event.currentTarget);
  if (!buttons.length) return;
  const currentIndex = buttons.indexOf(document.activeElement as HTMLButtonElement);
  let nextIndex = currentIndex;
  if (event.key === "ArrowDown" || (choosingIcon && event.key === "ArrowRight")) {
    nextIndex = (currentIndex + 1) % buttons.length;
  } else if (event.key === "ArrowUp" || (choosingIcon && event.key === "ArrowLeft")) {
    nextIndex = (currentIndex - 1 + buttons.length) % buttons.length;
  } else if (event.key === "Home") {
    nextIndex = 0;
  } else if (event.key === "End") {
    nextIndex = buttons.length - 1;
  } else {
    return;
  }
  event.preventDefault();
  buttons[nextIndex]?.focus();
}

export function ConversationActionsPopover({
  conversation,
  position,
  closing = false,
  choosingIcon,
  exporting = false,
  onChooseIcon,
  onStartRename,
  onShowIconPicker,
  onExport,
  onResetCustomization,
  titleConfigured,
  onGenerateTitle,
  onOpenTitleSettings,
  onDelete,
  onClose,
}: {
  conversation: ConversationSummary;
  position: ConversationActionsPosition;
  closing?: boolean;
  choosingIcon: boolean;
  exporting?: boolean;
  onChooseIcon: (icon: ConversationIcon | null) => void;
  onStartRename: () => void;
  onShowIconPicker: () => void;
  onExport?: (format: ConversationExportFormat) => void;
  onResetCustomization: () => void;
  titleConfigured: boolean;
  onGenerateTitle: () => void;
  onOpenTitleSettings: () => void;
  onDelete: () => void;
  onClose: (restoreFocus?: boolean) => void;
}) {
  const { t } = useTranslation();
  const layerRef = useRef<HTMLDivElement>(null);
  const exportAnchorRef = useRef<HTMLDivElement>(null);
  const exportTriggerRef = useRef<HTMLButtonElement>(null);
  const exportSubmenuRef = useRef<HTMLDivElement>(null);
  const [exportMenuOpen, setExportMenuOpen] = useState(false);
  const generating = conversation.titleStatus === "pending" || conversation.titleStatus === "running";
  const exportDisabled = exporting || conversation.subtitleCount === 0;
  const exportSubmenuEnabled = !closing && !choosingIcon && Boolean(onExport) && !exportDisabled;

  const virtualAnchor = useMemo(
    () => createPointVirtualElement(position.x, position.y),
    [position.x, position.y],
  );

  const mainFloating = useFloatingLayer({
    open: !closing,
    onClose: () => onClose(true),
    anchor: virtualAnchor,
    placement: "bottom-start",
    fallbackPlacements: ["top-start", "bottom-end", "top-end"],
    offset: 4,
    margin: 8,
    viewportInsets: false,
    dismiss: !closing,
  });

  useLayoutEffect(() => {
    mainFloating.refs.setFloating(layerRef.current);
  }, [mainFloating.refs]);

  const handleExportOpenChange = useCallback((nextOpen: boolean) => {
    if (!nextOpen) {
      setExportMenuOpen(false);
      return;
    }
    if (exportSubmenuEnabled) {
      setExportMenuOpen(true);
    }
  }, [exportSubmenuEnabled]);

  const exportSubmenuFloating = useFloatingLayer({
    open: exportMenuOpen && exportSubmenuEnabled,
    onOpenChange: handleExportOpenChange,
    anchor: exportAnchorRef,
    placement: "right-start",
    fallbackPlacements: ["left-start", "right-end", "left-end"],
    offset: { mainAxis: 10, crossAxis: -6 },
    margin: 8,
    viewportInsets: false,
  });

  const exportHover = useHover(exportSubmenuFloating.context, {
    enabled: exportSubmenuEnabled,
    delay: { open: 0, close: EXPORT_SUBMENU_CLOSE_DELAY_MS },
    handleClose: safePolygon({ buffer: 2 }),
  });
  const exportInteractions = useInteractions([exportHover]);

  const exportSubmenuPresence = useAnimatedPresence(
    exportMenuOpen && exportSubmenuEnabled,
    110,
  );

  useLayoutEffect(() => {
    exportSubmenuFloating.refs.setFloating(exportSubmenuPresence.mounted ? exportSubmenuRef.current : null);
  }, [exportSubmenuFloating.refs, exportSubmenuPresence.mounted]);

  const openExportSubmenu = useCallback((focusFirst = false) => {
    if (!exportSubmenuEnabled) return;
    setExportMenuOpen(true);
    if (focusFirst) {
      window.requestAnimationFrame(() => {
        exportSubmenuRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
      });
    }
  }, [exportSubmenuEnabled]);

  useEffect(() => {
    if (!exportSubmenuEnabled) {
      setExportMenuOpen(false);
    }
  }, [exportSubmenuEnabled]);

  useEffect(() => {
    if (closing) return;
    window.requestAnimationFrame(() => {
      layerRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    });
  }, [choosingIcon, closing]);

  const handleSubmenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    if (!buttons.length) return;
    const currentIndex = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "ArrowDown") {
      event.preventDefault();
      event.stopPropagation();
      buttons[(currentIndex + 1) % buttons.length]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      event.stopPropagation();
      buttons[(currentIndex - 1 + buttons.length) % buttons.length]?.focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      event.stopPropagation();
      buttons[0]?.focus();
    } else if (event.key === "End") {
      event.preventDefault();
      event.stopPropagation();
      buttons[buttons.length - 1]?.focus();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      setExportMenuOpen(false);
      exportTriggerRef.current?.focus();
    }
  };

  const submenuFlipLeft = exportSubmenuFloating.side === "left";
  const submenuAlignBottom = exportSubmenuFloating.placement.endsWith("-end");

  return createPortal(
    <div
      ref={layerRef}
      {...mainFloating.getFloatingProps({
        className: `conversation-actions-popover ${mainFloating.side === "above" ? "above" : ""} ${choosingIcon ? "choosing-icon" : ""}${closing ? " closing" : ""}`,
        role: choosingIcon ? "group" : "menu",
        "aria-label": choosingIcon
          ? t("conversations.chooseIcon")
          : t("conversations.manage", { title: conversation.title }),
        "aria-hidden": closing || undefined,
        inert: closing || undefined,
        style: mainFloating.positionStyle as CSSProperties,
        onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => movePopoverFocus(event, choosingIcon),
      })}
    >
      {choosingIcon ? (
        <>
          <span className="conversation-icon-picker-label">{t("conversations.chooseIcon")}</span>
          <div className="conversation-icon-picker">
            <button
              className={conversation.icon === "message" ? "selected" : ""}
              type="button"
              aria-label={t("conversations.icons.default")}
              data-tooltip={t("conversations.icons.default")}
              onClick={() => onChooseIcon(conversation.summaryIcon && conversation.summaryIcon !== "message" ? "message" : null)}
            >
              <MessageSquareText size={18} />
            </button>
            {CONVERSATION_ICON_KEYS.filter((icon) => icon !== "message").map((icon) => (
              <button
                key={icon}
                className={conversation.icon === icon ? "selected" : ""}
                type="button"
                aria-label={t(`conversations.icons.${icon}`)}
                data-tooltip={t(`conversations.icons.${icon}`)}
                onClick={() => onChooseIcon(icon)}
              >
                <ConversationIconView icon={icon} size={18} />
              </button>
            ))}
          </div>
        </>
      ) : (
        <>
          <button type="button" role="menuitem" onClick={onStartRename}><Pencil size={16} />{t("conversations.rename")}</button>
          <button type="button" role="menuitem" onClick={onShowIconPicker}><Shapes size={16} />{t("conversations.changeIcon")}</button>
          {conversation.customized && (
            <button type="button" role="menuitem" onClick={onResetCustomization}><RotateCcw size={16} />{t("conversations.resetCustomization")}</button>
          )}
          {!conversation.active && conversation.subtitleCount > 0 && <>
            <button type="button" role="menuitem"
              disabled={generating || conversation.hasCustomTitle}
              data-tooltip={conversation.hasCustomTitle ? t("conversations.titleClearCustom") : undefined}
              onClick={titleConfigured ? onGenerateTitle : onOpenTitleSettings}>
              {generating ? <LoaderCircle className="spinning" size={16} /> : <Sparkles size={16} />}
              {t(generating ? "conversations.titleGenerating" : conversation.summaryTitle
                ? "conversations.titleRegenerate" : "conversations.titleGenerate")}
            </button>
            {conversation.hasCustomTitle && <p className="conversation-action-note">{t("conversations.titleClearCustom")}</p>}
            {conversation.titleStatus === "failed" && (
              <InlineAlert tone="error" compact className="conversation-action-note error">
                {t(`errors.${conversation.titleError ?? "conversations.title_service_failed"}`)}
              </InlineAlert>
            )}
            {(!titleConfigured || conversation.titleStatus === "failed") && <button type="button" role="menuitem" onClick={onOpenTitleSettings}>
              <Settings2 size={16} />{t("conversations.titleSettings")}
            </button>}
          </>}
          {onExport && (
            <div
              ref={exportAnchorRef}
              {...exportInteractions.getReferenceProps({
                className: "conversation-action-submenu-anchor",
              })}
            >
              <button
                ref={exportTriggerRef}
                className={`conversation-action-submenu${exportMenuOpen ? " submenu-open" : ""}`}
                type="button"
                role="menuitem"
                aria-haspopup="menu"
                aria-expanded={exportMenuOpen}
                disabled={exportDisabled}
                data-tooltip={conversation.subtitleCount === 0 ? t("conversations.export.empty") : undefined}
                onClick={(event) => {
                  if (exportDisabled) return;
                  if (event.detail === 0) {
                    openExportSubmenu(true);
                  } else {
                    openExportSubmenu(false);
                  }
                }}
                onKeyDown={(event) => {
                  if (event.key === "ArrowRight" && !exportDisabled) {
                    event.preventDefault();
                    event.stopPropagation();
                    openExportSubmenu(true);
                  }
                }}
              >
                {exporting ? <LoaderCircle className="spinning" size={16} /> : <Download size={16} />}
                <span className="conversation-action-label">{t(exporting ? "conversations.export.exporting" : "conversations.export.action")}</span>
                {!exporting && <ChevronRight className="conversation-action-chevron" size={14} aria-hidden="true" />}
              </button>
              {exportSubmenuPresence.mounted && (
                <div
                  ref={exportSubmenuRef}
                  {...exportInteractions.getFloatingProps({
                    className: [
                      "conversation-export-submenu",
                      submenuFlipLeft ? "flip-left" : "",
                      submenuAlignBottom ? "align-bottom" : "",
                      exportSubmenuPresence.closing ? "closing" : "",
                    ].filter(Boolean).join(" "),
                    role: "menu",
                    "aria-label": t("conversations.export.chooseFormat"),
                    "aria-hidden": exportSubmenuPresence.closing || undefined,
                    inert: exportSubmenuPresence.closing || undefined,
                    style: exportSubmenuFloating.positionStyle as CSSProperties,
                    onKeyDown: handleSubmenuKeyDown,
                  })}
                >
                  <button type="button" role="menuitem" disabled={exporting} onClick={() => onExport("txt")}>
                    <FileText size={16} />{t("conversations.export.txt")}
                  </button>
                  <button type="button" role="menuitem" disabled={exporting} onClick={() => onExport("json")}>
                    <FileJson size={16} />{t("conversations.export.json")}
                  </button>
                </div>
              )}
            </div>
          )}
          <div className="conversation-actions-separator" role="separator" />
          <button
            className="conversation-action-delete"
            type="button"
            role="menuitem"
            onClick={onDelete}
          ><Trash2 size={16} />{t("conversations.delete")}</button>
        </>
      )}
    </div>,
    document.body,
  );
}

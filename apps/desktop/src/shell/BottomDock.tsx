import { useCallback, useEffect, useId, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, ReactNode, Ref } from "react";
import { useTranslation } from "react-i18next";
import { Eye, GraduationCap, MessageSquare, MessageSquarePlus, Mic, MoreHorizontal, Radar, Shrink, SlidersHorizontal, Square, Workflow } from "lucide-react";

import type { Page } from "../shared/protocol/lookup";

const COMPACT_DOCK_QUERY = "(max-width: 520px)";

function assignRef<T>(ref: Ref<T> | undefined, value: T | null) {
  if (!ref) return;
  if (typeof ref === "function") {
    ref(value);
  } else {
    ref.current = value;
  }
}

function useCompactDock(): boolean {
  const [compact, setCompact] = useState(() => (
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia(COMPACT_DOCK_QUERY).matches
      : false
  ));

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
    const mql = window.matchMedia(COMPACT_DOCK_QUERY);
    setCompact(mql.matches);
    const onChange = (event: MediaQueryListEvent) => setCompact(event.matches);
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, []);

  return compact;
}

export function BottomDock({
  learningAvailable,
  automationAvailable,
  chatboxAvailable,
  page,
  running,
  chatboxOpen,
  captureDisabled,
  captureReason,
  networkCaptureVisible = false,
  networkCaptureRunning = false,
  networkCaptureDisabled = false,
  chatboxDisabled,
  chatboxButtonRef,
  onPageChange,
  onPageIntent,
  onCompact,
  onChatbox,
  onCapture,
  onNetworkCapture,
  onVision,
  visionDisabled,
  updateAvailable = false,
}: {
  learningAvailable: boolean;
  automationAvailable: boolean;
  chatboxAvailable: boolean;
  page: Page;
  running: boolean;
  captureDisabled: boolean;
  captureReason?: string | null;
  networkCaptureVisible?: boolean;
  networkCaptureRunning?: boolean;
  networkCaptureDisabled?: boolean;
  chatboxOpen: boolean;
  chatboxDisabled: boolean;
  chatboxButtonRef: Ref<HTMLButtonElement>;
  onPageChange: (page: Page) => void;
  onPageIntent?: (page: Page) => void;
  onCompact: () => void;
  onChatbox: () => void;
  onCapture: () => void;
  onNetworkCapture?: () => void;
  onVision?: () => void;
  visionDisabled?: boolean;
  updateAvailable?: boolean;
}) {
  const { t } = useTranslation();
  const isCompact = useCompactDock();
  const [overflowOpen, setOverflowOpen] = useState(false);
  const pendingFocusRef = useRef<"first" | "last" | null>(null);
  const dockRef = useRef<HTMLElement | null>(null);
  const overflowTriggerRef = useRef<HTMLButtonElement | null>(null);
  const overflowMenuRef = useRef<HTMLDivElement | null>(null);
  const overflowMenuId = useId();
  const networkLabel = t(networkCaptureRunning ? "capture.networkStop" : "capture.networkStart");
  const moreLabel = t("navigation.more");

  const setOverflowTriggerRef = useCallback((node: HTMLButtonElement | null) => {
    overflowTriggerRef.current = node;
    if (chatboxAvailable) assignRef(chatboxButtonRef, node);
  }, [chatboxAvailable, chatboxButtonRef]);

  useEffect(() => {
    if (!isCompact && overflowOpen) {
      setOverflowOpen(false);
    }
  }, [isCompact, overflowOpen]);

  const getEnabledMenuItems = useCallback(() => (
    Array.from(
      overflowMenuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [],
    )
  ), []);

  useEffect(() => {
    if (!overflowOpen) return;
    if (pendingFocusRef.current) {
      const target = pendingFocusRef.current;
      pendingFocusRef.current = null;
      const items = getEnabledMenuItems();
      if (items.length > 0) {
        (target === "last" ? items[items.length - 1] : items[0]).focus();
      }
    }

    const handlePointerDown = (event: PointerEvent) => {
      const node = event.target as Node | null;
      if (node && dockRef.current?.contains(node)) return;
      setOverflowOpen(false);
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      setOverflowOpen(false);
      overflowTriggerRef.current?.focus();
    };
    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [overflowOpen, getEnabledMenuItems]);

  const handleOverflowTriggerKeyDown = (event: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      pendingFocusRef.current = event.key === "ArrowUp" ? "last" : "first";
      setOverflowOpen(true);
    } else if (event.key === "Escape" && overflowOpen) {
      event.preventDefault();
      setOverflowOpen(false);
    }
  };

  const handleOverflowMenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const items = getEnabledMenuItems();
    if (event.key === "Escape") {
      event.preventDefault();
      setOverflowOpen(false);
      overflowTriggerRef.current?.focus();
      return;
    }
    if (event.key === "Tab") {
      setOverflowOpen(false);
      return;
    }
    if (items.length === 0) return;
    const currentIndex = items.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "ArrowDown") {
      event.preventDefault();
      items[(currentIndex + 1) % items.length].focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      items[(currentIndex <= 0 ? items.length : currentIndex) - 1].focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      items[0].focus();
    } else if (event.key === "End") {
      event.preventDefault();
      items[items.length - 1].focus();
    }
  };

  const triggerOverflowAction = (action: () => void) => {
    setOverflowOpen(false);
    action();
  };

  const overflowHasActiveState = overflowOpen || chatboxOpen || networkCaptureRunning;

  return (
    <nav
      ref={dockRef}
      className={`bottom-dock ${chatboxOpen ? "chatbox-open" : ""} ${overflowOpen ? "overflow-open" : ""}`}
      aria-label={t("navigation.main")}
    >
      <DockButton label={t("navigation.live")} active={page === "live"} onClick={() => onPageChange("live")}><MessageSquare /></DockButton>
      {learningAvailable && <DockButton label={t("navigation.learning")} active={page === "learning"} onIntent={() => onPageIntent?.("learning")} onClick={() => onPageChange("learning")}><GraduationCap /></DockButton>}
      {automationAvailable && <DockButton label={t("navigation.automation")} active={page === "automation"} onIntent={() => onPageIntent?.("automation")} onClick={() => onPageChange("automation")}><Workflow /></DockButton>}
      <DockButton label={t("navigation.settings")} active={page === "settings"} badge={updateAvailable} onIntent={() => onPageIntent?.("settings")} onClick={() => onPageChange("settings")}><SlidersHorizontal /></DockButton>
      <i className="dock-divider" aria-hidden="true" />
      {isCompact ? (
        <>
          <DockButton
            label={moreLabel}
            className="dock-overflow-trigger"
            active={overflowHasActiveState}
            expanded={overflowOpen}
            haspopup="menu"
            controls={overflowMenuId}
            buttonRef={setOverflowTriggerRef}
            onKeyDown={handleOverflowTriggerKeyDown}
            onClick={() => {
              if (!overflowOpen) pendingFocusRef.current = "first";
              setOverflowOpen((open) => !open);
            }}
          >
            <MoreHorizontal />
          </DockButton>
          {overflowOpen && (
            <div
              ref={overflowMenuRef}
              id={overflowMenuId}
              className="dock-overflow-popover"
              role="menu"
              aria-label={moreLabel}
              onKeyDown={handleOverflowMenuKeyDown}
            >
              <button
                type="button"
                role="menuitem"
                className="dock-overflow-item"
                onClick={() => triggerOverflowAction(onCompact)}
              >
                <Shrink aria-hidden="true" />
                <span>{t("navigation.compact")}</span>
              </button>
              {chatboxAvailable && (
                <button
                  type="button"
                  role="menuitem"
                  className={`dock-overflow-item ${chatboxOpen ? "active" : ""}`}
                  disabled={chatboxDisabled}
                  onClick={() => triggerOverflowAction(onChatbox)}
                >
                  <MessageSquarePlus aria-hidden="true" />
                  <span>{t("navigation.chatbox")}</span>
                </button>
              )}
              {onVision && (
                <button
                  type="button"
                  role="menuitem"
                  className="dock-overflow-item"
                  disabled={visionDisabled}
                  onClick={() => triggerOverflowAction(onVision)}
                >
                  <Eye aria-hidden="true" />
                  <span>{t("visionWindow.title")}</span>
                </button>
              )}
              {networkCaptureVisible && onNetworkCapture && (
                <button
                  type="button"
                  role="menuitem"
                  className={`dock-overflow-item ${networkCaptureRunning ? "active" : ""}`}
                  disabled={networkCaptureDisabled}
                  onClick={() => triggerOverflowAction(onNetworkCapture)}
                >
                  <Radar aria-hidden="true" />
                  <span>{networkLabel}</span>
                </button>
              )}
            </div>
          )}
        </>
      ) : (
        <>
          <DockButton label={t("navigation.compact")} tonal onClick={onCompact}><Shrink /></DockButton>
          {chatboxAvailable && <DockButton
            label={t("navigation.chatbox")}
            active={chatboxOpen}
            disabled={chatboxDisabled}
            buttonRef={chatboxButtonRef}
            expanded={chatboxOpen}
            onClick={onChatbox}
          ><MessageSquarePlus /></DockButton>}
          {onVision && <DockButton label={t("visionWindow.title")} disabled={visionDisabled} onClick={onVision}><Eye /></DockButton>}
          {networkCaptureVisible && onNetworkCapture && (
            <DockButton
              label={networkLabel}
              active={networkCaptureRunning}
              disabled={networkCaptureDisabled}
              onClick={onNetworkCapture}
            >
              <Radar />
            </DockButton>
          )}
        </>
      )}
      <DockButton label={t(running ? "capture.stop" : "capture.start")} tooltip={!running && captureReason ? t(captureReason) : undefined} primary disabled={captureDisabled} onClick={onCapture}>{running ? <Square /> : <Mic />}</DockButton>
    </nav>
  );
}

function DockButton({ label, tooltip, className = "", active = false, tonal = false, primary = false, disabled = false, badge = false, expanded, haspopup, controls, buttonRef, onIntent, onKeyDown, onClick, children }: {
  label: string;
  tooltip?: string;
  className?: string;
  active?: boolean;
  tonal?: boolean;
  primary?: boolean;
  disabled?: boolean;
  badge?: boolean;
  expanded?: boolean;
  haspopup?: "menu";
  controls?: string;
  buttonRef?: Ref<HTMLButtonElement>;
  onIntent?: () => void;
  onKeyDown?: (event: ReactKeyboardEvent<HTMLButtonElement>) => void;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      ref={buttonRef}
      className={`dock-button ${className} ${active ? "active" : ""} ${tonal ? "tonal" : ""} ${primary ? "primary" : ""}`.trim()}
      aria-label={label}
      aria-current={active && expanded === undefined ? "page" : undefined}
      aria-expanded={expanded}
      aria-haspopup={haspopup}
      aria-controls={controls}
      data-tooltip={tooltip ?? label}
      disabled={disabled}
      onFocus={onIntent}
      onPointerDown={onIntent}
      onPointerEnter={onIntent}
      onKeyDown={onKeyDown}
      onClick={onClick}
    >
      {children}
      {badge && <span className="dock-button-badge" aria-hidden="true" />}
    </button>
  );
}

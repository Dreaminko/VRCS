import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { detectStickyViewportInsets, useAnchoredPopover } from "../hooks/use-anchored-popover";
import { useAnimatedPresence } from "../hooks/use-animated-presence";
import { useBusyMinWidth } from "../hooks/use-busy-min-width";
import { isImeComposingEvent } from "../lib/ime";
import { placeAnchoredPopover, type PopoverPreferredSide } from "../lib/popover-placement";

const POPCONFIRM_CLOSE_MS = 120;
const POPCONFIRM_WIDTH = 304;
const POPCONFIRM_FALLBACK_HEIGHT = 148;

export interface PopconfirmProps {
  open: boolean;
  anchorRef: RefObject<HTMLElement | null>;
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  tone?: "danger" | "primary";
  placement?: PopoverPreferredSide;
  busy?: boolean;
  busyLabel?: string;
  icon?: ReactNode;
  returnFocusRef?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onConfirm: () => void | Promise<void>;
}

export function Popconfirm({
  open,
  anchorRef,
  title,
  message,
  confirmLabel,
  tone = "danger",
  placement = "auto",
  busy = false,
  busyLabel,
  icon,
  returnFocusRef,
  onClose,
  onConfirm,
}: PopconfirmProps) {
  const presence = useAnimatedPresence(open, POPCONFIRM_CLOSE_MS);
  const retainedRef = useRef({
    title,
    message,
    confirmLabel,
    tone,
    placement,
    icon,
  });
  if (open) {
    retainedRef.current = { title, message, confirmLabel, tone, placement, icon };
  }

  if (!presence.mounted || typeof document === "undefined") {
    return null;
  }

  const activeProps = open ? { title, message, confirmLabel, tone, placement, icon } : retainedRef.current;

  return (
    <PopconfirmSurface
      closing={presence.closing}
      anchorRef={anchorRef}
      title={activeProps.title}
      message={activeProps.message}
      confirmLabel={activeProps.confirmLabel}
      tone={activeProps.tone}
      placement={activeProps.placement}
      busy={busy}
      busyLabel={busyLabel}
      icon={activeProps.icon}
      returnFocusRef={returnFocusRef}
      onClose={onClose}
      onConfirm={onConfirm}
    />
  );
}

function PopconfirmSurface({
  closing,
  anchorRef,
  title,
  message,
  confirmLabel,
  tone = "danger",
  placement: preferredSide = "auto",
  busy = false,
  busyLabel,
  icon,
  returnFocusRef,
  onClose,
  onConfirm,
}: Omit<PopconfirmProps, "open"> & { closing: boolean }) {
  const { t } = useTranslation();
  const surfaceRef = useRef<HTMLElement>(null);
  const cancelButtonRef = useRef<HTMLButtonElement>(null);
  const confirmButtonLock = useBusyMinWidth(busy);
  const [measuredHeight, setMeasuredHeight] = useState(POPCONFIRM_FALLBACK_HEIGHT);
  const inDialog = Boolean(anchorRef.current?.closest('[role="dialog"]'));
  const stickyInsets = inDialog
    ? { viewportTop: 16, viewportBottomInset: 16 }
    : detectStickyViewportInsets(anchorRef.current);

  const requestClose = useCallback(() => {
    if (busy || closing) return;
    onClose();
  }, [busy, closing, onClose]);

  const { anchor, viewport } = useAnchoredPopover({
    enabled: !closing,
    anchorSource: anchorRef,
    popoverRef: surfaceRef,
    viewportTop: stickyInsets.viewportTop,
    viewportBottomInset: stickyInsets.viewportBottomInset,
    onClose: requestClose,
  });

  useEffect(() => {
    const el = surfaceRef.current;
    if (!el) return;
    const h = el.offsetHeight;
    if (h > 0 && Math.abs(h - measuredHeight) > 1) {
      setMeasuredHeight(h);
    }
  });

  useEffect(() => {
    if (closing) return;
    const frame = window.requestAnimationFrame(() => {
      cancelButtonRef.current?.focus({ preventScroll: true });
    });

    const onPointerDown = (event: PointerEvent) => {
      if (busy) return;
      const target = event.target as Node | null;
      if (!target) return;
      if (surfaceRef.current?.contains(target)) return;
      if (inDialog && target instanceof Element && target.classList.contains("api-profile-dialog-backdrop")) {
        const swallowBackdropMouseDown = (mouseEvent: MouseEvent) => {
          mouseEvent.preventDefault();
          mouseEvent.stopPropagation();
        };
        window.addEventListener("mousedown", swallowBackdropMouseDown, { capture: true, once: true });
        window.setTimeout(() => {
          window.removeEventListener("mousedown", swallowBackdropMouseDown, true);
        }, 0);
      }
      onClose();
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (isImeComposingEvent(event)) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        if (!busy) onClose();
        return;
      }
      if (event.key !== "Tab" || !surfaceRef.current) return;
      event.stopPropagation();
      const focusable = Array.from(
        surfaceRef.current.querySelectorAll<HTMLElement>("button:not(:disabled)"),
      );
      if (focusable.length === 0) {
        event.preventDefault();
        return;
      }
      const currentIndex = focusable.indexOf(document.activeElement as HTMLElement);
      event.preventDefault();
      if (currentIndex === -1) {
        (event.shiftKey ? focusable[focusable.length - 1] : focusable[0]).focus();
      } else {
        const nextIndex = (currentIndex + (event.shiftKey ? -1 : 1) + focusable.length) % focusable.length;
        focusable[nextIndex].focus();
      }
    };

    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
      const targetFocus = returnFocusRef?.current ?? anchorRef.current;
      const active = document.activeElement;
      if (!active || active === document.body || surfaceRef.current?.contains(active)) {
        targetFocus?.focus({ preventScroll: true });
      }
    };
  }, [anchorRef, busy, closing, onClose, returnFocusRef]);

  const isHorizontalPreference = preferredSide === "right" || preferredSide === "left";
  const resolvedPlacement = placeAnchoredPopover({
    anchor,
    popoverWidth: POPCONFIRM_WIDTH,
    popoverHeight: measuredHeight,
    viewportWidth: viewport.width,
    viewportHeight: viewport.height,
    viewportTop: stickyInsets.viewportTop,
    viewportBottomInset: stickyInsets.viewportBottomInset,
    margin: 16,
    gap: isHorizontalPreference ? 10 : 8,
    preferredSide,
    arrowInset: isHorizontalPreference ? 16 : 18,
    arrowSize: 10,
  });

  const style: CSSProperties = resolvedPlacement.side === "right" || resolvedPlacement.side === "left"
    ? {
        top: resolvedPlacement.top,
        left: resolvedPlacement.left,
        width: resolvedPlacement.width,
        "--arrow-top": `${resolvedPlacement.arrowTop}px`,
      } as CSSProperties
    : resolvedPlacement.side === "below"
      ? {
          top: anchor.bottom + 8,
          left: resolvedPlacement.left,
          width: resolvedPlacement.width,
          "--arrow-left": `${resolvedPlacement.arrowLeft}px`,
        } as CSSProperties
      : {
          bottom: viewport.height - (anchor.top - 8),
          left: resolvedPlacement.left,
          width: resolvedPlacement.width,
          "--arrow-left": `${resolvedPlacement.arrowLeft}px`,
        } as CSSProperties;

  const confirmText = confirmLabel ?? t("common.delete");

  return createPortal(
    <section
      ref={surfaceRef}
      className={[
        "popconfirm-surface",
        `popover-${resolvedPlacement.side}`,
        tone === "primary" ? "is-primary" : "is-danger",
        inDialog ? "popconfirm-in-dialog" : "",
        closing ? "closing" : "",
      ].filter(Boolean).join(" ")}
      style={style}
      role="alertdialog"
      aria-modal="false"
      aria-label={title}
      aria-hidden={closing || undefined}
      inert={closing || undefined}
    >
      <div className={`popconfirm-body${icon ? "" : " no-icon"}`}>
        {icon && <span className="popconfirm-icon" aria-hidden="true">{icon}</span>}
        <div className="popconfirm-copy">
          <strong>{title}</strong>
          <p>{message}</p>
        </div>
      </div>
      <div className="popconfirm-actions">
        <button
          ref={cancelButtonRef}
          className="secondary-button"
          type="button"
          disabled={busy}
          onClick={requestClose}
        >
          {t("common.cancel")}
        </button>
        <button
          ref={confirmButtonLock.ref}
          style={confirmButtonLock.minWidthStyle}
          className={tone === "primary" ? "primary-button" : "secondary-button popconfirm-danger-button"}
          type="button"
          disabled={busy}
          onClick={() => void onConfirm()}
        >
          {busy ? busyLabel ?? t("common.loading") : confirmText}
        </button>
      </div>
      <i className="popconfirm-arrow" aria-hidden="true" />
    </section>,
    document.body,
  );
}

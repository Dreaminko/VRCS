import { useCallback, useLayoutEffect, useMemo, useRef, type CSSProperties, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { FloatingFocusManager, type Placement } from "@floating-ui/react";
import { useTranslation } from "react-i18next";

import { useAnimatedPresence } from "../hooks/use-animated-presence";
import { useBusyMinWidth } from "../hooks/use-busy-min-width";
import {
  toFloatingPlacement,
  useFloatingLayer,
  type PopoverPreferredSide,
} from "../hooks/use-floating-layer";

const POPCONFIRM_CLOSE_MS = 120;
const POPCONFIRM_WIDTH = 304;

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

function getPopconfirmFallbackPlacements(preferredSide: PopoverPreferredSide): Placement[] {
  switch (preferredSide) {
    case "right":
      return ["left-start", "bottom", "top"];
    case "left":
      return ["right-start", "bottom", "top"];
    case "above":
      return ["bottom"];
    case "below":
    case "auto":
    default:
      return ["top"];
  }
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
  const arrowRef = useRef<HTMLElement>(null);
  const cancelButtonRef = useRef<HTMLButtonElement>(null);
  const confirmButtonLock = useBusyMinWidth(busy);
  const inDialog = Boolean(anchorRef.current?.closest('[role="dialog"]'));
  const isHorizontalPreference = preferredSide === "right" || preferredSide === "left";

  const requestClose = useCallback(() => {
    if (busy || closing) return;
    onClose();
  }, [busy, closing, onClose]);

  const fallbackPlacements = useMemo(
    () => getPopconfirmFallbackPlacements(preferredSide),
    [preferredSide],
  );

  const floating = useFloatingLayer({
    open: !closing,
    onClose: requestClose,
    anchor: anchorRef,
    placement: toFloatingPlacement(preferredSide),
    fallbackPlacements,
    offset: isHorizontalPreference ? 10 : 8,
    margin: 16,
    viewportInsets: inDialog ? { top: 16, bottom: 16 } : "auto",
    arrowRef,
    arrowPadding: isHorizontalPreference ? 16 : 18,
    size: true,
    hideWhenAnchorHidden: true,
    dismiss: {
      enabled: !closing && !busy,
      escapeKey: true,
      outsidePressEvent: "pointerdown",
      outsidePress: (event) => {
        if (busy) return false;
        const target = event.target as Node | null;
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
        return true;
      },
    },
  });

  useLayoutEffect(() => {
    floating.refs.setFloating(surfaceRef.current);
  }, [floating.refs]);

  const width = floating.availableSize
    ? Math.min(POPCONFIRM_WIDTH, Math.max(220, floating.availableSize.width))
    : POPCONFIRM_WIDTH;

  const isHorizontalSide = floating.side === "right" || floating.side === "left";
  const style: CSSProperties = {
    ...floating.positionStyle,
    width,
    maxHeight: floating.availableSize ? floating.availableSize.height : undefined,
    ...(isHorizontalSide
      ? { "--arrow-top": `${Math.round(floating.arrowY ?? 16)}px` }
      : { "--arrow-left": `${Math.round(floating.arrowX ?? 18)}px` }),
  } as CSSProperties;

  const confirmText = confirmLabel ?? t("common.delete");
  const focusReturnTarget = returnFocusRef?.current ? returnFocusRef : anchorRef;

  return createPortal(
    <FloatingFocusManager
      context={floating.context}
      modal={false}
      disabled={closing}
      initialFocus={cancelButtonRef}
      returnFocus={focusReturnTarget}
      closeOnFocusOut={false}
    >
      <section
        ref={surfaceRef}
        {...floating.getFloatingProps({
          className: [
            "popconfirm-surface",
            `popover-${floating.side}`,
            tone === "primary" ? "is-primary" : "is-danger",
            inDialog ? "popconfirm-in-dialog" : "",
            closing ? "closing" : "",
          ].filter(Boolean).join(" "),
          style,
          role: "alertdialog",
          "aria-modal": false,
          "aria-label": title,
          "aria-hidden": closing || undefined,
          inert: closing || undefined,
        })}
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
            aria-busy={busy || undefined}
            disabled={busy}
            onClick={() => void onConfirm()}
          >
            {busy ? busyLabel ?? t("common.loading") : confirmText}
          </button>
        </div>
        <i ref={arrowRef} className="popconfirm-arrow" aria-hidden="true" />
      </section>
    </FloatingFocusManager>,
    document.body,
  );
}

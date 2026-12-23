import { X } from "lucide-react";
import { useEffect, useRef, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { useAnimatedPresence } from "../hooks/use-animated-presence";
import { isImeComposingEvent } from "../lib/ime";

export const DIALOG_CLOSE_MS = 160;

const FOCUSABLE_SELECTOR = [
  "button:not(:disabled)",
  "input:not(:disabled):not([type=\"hidden\"])",
  "textarea:not(:disabled)",
  "select:not(:disabled)",
  "[tabindex]:not([tabindex=\"-1\"])",
].join(", ");

// Nested dialogs (for example a confirmation above an editor) only react to keys when they are on top.
const dialogStack: HTMLElement[] = [];
let openDialogCount = 0;
let previousBodyOverflow = "";

export function ModalDialog({
  open = true,
  label,
  saving,
  returnFocusRef,
  className,
  autoFocus = false,
  onClose,
  children,
}: {
  open?: boolean;
  label: string;
  saving: boolean;
  returnFocusRef: RefObject<HTMLElement | null>;
  className?: string;
  autoFocus?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const dialogRef = useRef<HTMLElement>(null);
  const closeRef = useRef(onClose);
  const presence = useAnimatedPresence(open, DIALOG_CLOSE_MS);
  const isClosing = presence.closing;
  const isActive = open && !isClosing;
  const busy = saving || isClosing;
  const savingRef = useRef(busy);

  const retainedChildrenRef = useRef<ReactNode>(null);
  const retainedLabelRef = useRef(label);
  const retainedClassNameRef = useRef(className);
  if (open) {
    retainedChildrenRef.current = children;
    retainedLabelRef.current = label;
    retainedClassNameRef.current = className;
  } else if (!presence.mounted) {
    retainedChildrenRef.current = null;
  }

  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    savingRef.current = busy;
  }, [busy]);

  useEffect(() => {
    if (!presence.mounted) return;
    if (openDialogCount === 0) previousBodyOverflow = document.body.style.overflow;
    openDialogCount += 1;
    document.body.style.overflow = "hidden";
    return () => {
      openDialogCount -= 1;
      if (openDialogCount === 0) document.body.style.overflow = previousBodyOverflow;
    };
  }, [presence.mounted]);

  useEffect(() => {
    if (!isActive) return;
    const dialog = dialogRef.current;
    if (dialog) dialogStack.push(dialog);
    const frame = autoFocus
      ? window.requestAnimationFrame(() => {
          dialogRef.current?.querySelector<HTMLElement>(FOCUSABLE_SELECTOR)?.focus();
        })
      : null;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (dialogStack[dialogStack.length - 1] !== dialogRef.current) return;
      if (isImeComposingEvent(event)) return;
      if (event.key === "Escape") {
        event.preventDefault();
        if (!savingRef.current) closeRef.current();
        return;
      }
      if (event.key !== "Tab" || !dialogRef.current) return;

      const focusable = Array.from(
        dialogRef.current.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
      ).filter((element) => element.getClientRects().length > 0 && !element.closest("[inert]"));
      if (!focusable.length) return;

      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && (
        document.activeElement === first
        || !dialogRef.current.contains(document.activeElement)
      )) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && (
        document.activeElement === last
        || !dialogRef.current.contains(document.activeElement)
      )) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", handleKeyDown);
    return () => {
      if (frame !== null) window.cancelAnimationFrame(frame);
      document.removeEventListener("keydown", handleKeyDown);
      const index = dialog ? dialogStack.lastIndexOf(dialog) : -1;
      if (index !== -1) dialogStack.splice(index, 1);
      const activeElement = document.activeElement;
      if (!activeElement || activeElement === document.body || Boolean(dialog?.contains(activeElement))) {
        returnFocusRef.current?.focus();
      }
    };
  }, [autoFocus, isActive, returnFocusRef]);

  if (!presence.mounted) return null;

  const renderedLabel = open ? label : retainedLabelRef.current;
  const renderedClassName = open ? className : retainedClassNameRef.current;
  const renderedChildren = open ? children : retainedChildrenRef.current;

  return createPortal(
    <div
      className={["api-profile-dialog-backdrop", isClosing ? "closing" : ""].filter(Boolean).join(" ")}
      aria-hidden={isClosing || undefined}
      inert={isClosing || undefined}
      onMouseDown={(event) => {
        if (!busy && event.target === event.currentTarget) onClose();
      }}
    >
      <section
        className={["api-profile-dialog", renderedClassName].filter(Boolean).join(" ")}
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label={renderedLabel}
      >
        <button
          className="api-profile-dialog-close"
          type="button"
          aria-label={t("common.close")}
          disabled={busy}
          onClick={onClose}
        >
          <X size={18} aria-hidden="true" />
        </button>
        {renderedChildren}
      </section>
    </div>,
    document.body,
  );
}

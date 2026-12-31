import { useRef, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { useBusyMinWidth } from "../hooks/use-busy-min-width";
import { ModalDialog } from "./ModalDialog";

// In-app replacement for the native window.confirm/window.alert prompts.
export function ConfirmDialog({
  open = true,
  title,
  message,
  confirmLabel,
  busy = false,
  busyLabel,
  icon,
  returnFocusRef,
  onClose,
  onConfirm,
}: {
  open?: boolean;
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  busy?: boolean;
  busyLabel?: string;
  icon?: ReactNode;
  returnFocusRef?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onConfirm?: () => void | Promise<void>;
}) {
  const { t } = useTranslation();
  // Capture the active control before opening so cancelling returns focus to buttons or form fields.
  const wasOpenRef = useRef(false);
  const capturedFocusRef = useRef<HTMLElement | null>(null);
  if (open && !wasOpenRef.current) {
    capturedFocusRef.current = document.activeElement instanceof HTMLElement && document.activeElement !== document.body
      ? document.activeElement
      : null;
  }
  wasOpenRef.current = open;
  const confirmText = confirmLabel ?? t("common.understood");
  const confirmWidthLock = useBusyMinWidth(busy);
  return (
    <ModalDialog
      open={open}
      label={title}
      saving={busy}
      returnFocusRef={returnFocusRef ?? capturedFocusRef}
      className="confirm-dialog"
      onClose={onClose}
    >
      <div className="api-profile-editor">
        <div className="api-profile-editor-heading"><strong>{title}</strong></div>
        <div className="api-profile-editor-content">
          <p className="confirm-dialog-description">{message}</p>
        </div>
        <div className="api-profile-editor-actions">
          <div />
          <div className="settings-inline-actions">
            {onConfirm ? (
              <>
                <button className="secondary-button" type="button" autoFocus disabled={busy} onClick={onClose}>
                  {t("common.cancel")}
                </button>
                <button
                  ref={confirmWidthLock.ref}
                  style={confirmWidthLock.minWidthStyle}
                  className="secondary-button api-danger-button"
                  type="button"
                  aria-busy={busy || undefined}
                  disabled={busy}
                  onClick={() => void onConfirm()}
                >
                  {icon}
                  {busy ? busyLabel ?? t("common.loading") : confirmText}
                </button>
              </>
            ) : (
              <button className="primary-button" type="button" autoFocus onClick={onClose}>
                {confirmText}
              </button>
            )}
          </div>
        </div>
      </div>
    </ModalDialog>
  );
}

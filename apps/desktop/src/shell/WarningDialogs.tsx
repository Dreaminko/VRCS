import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { TriangleAlert } from "lucide-react";

import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";

const WARNING_DIALOG_CLOSE_MS = 160;

export function VrchatNotRunningDialog({ open = true, onClose }: { open?: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  return (
    <WarningDialog
      open={open}
      id="vrchat-warning"
      title={t("warnings.vrchat.title")}
      description={t("warnings.vrchat.description")}
      onClose={onClose}
    />
  );
}

function WarningDialog({ open = true, id, title, description, onClose }: {
  open?: boolean;
  id: string;
  title: string;
  description: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const confirmRef = useRef<HTMLButtonElement>(null);
  const dialogRef = useRef<HTMLElement>(null);
  const onCloseRef = useRef(onClose);
  const presence = useAnimatedPresence(open, WARNING_DIALOG_CLOSE_MS);
  const isActive = open && !presence.closing;

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    if (!isActive) return;
    const dialog = dialogRef.current;
    const previousFocus = document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null;
    confirmRef.current?.focus();
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
      if (event.key === "Tab") {
        event.preventDefault();
        confirmRef.current?.focus();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      const activeElement = document.activeElement;
      if (!activeElement || activeElement === document.body || Boolean(dialog?.contains(activeElement))) {
        previousFocus?.focus();
      }
    };
  }, [isActive]);

  if (!presence.mounted) return null;

  return (
    <div
      className={["warning-dialog-backdrop", presence.closing ? "closing" : ""].filter(Boolean).join(" ")}
      aria-hidden={presence.closing || undefined}
      inert={presence.closing || undefined}
      onMouseDown={(event) => {
        if (!presence.closing && event.target === event.currentTarget) onClose();
      }}
    >
      <section
        ref={dialogRef}
        className="warning-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${id}-title`}
        aria-describedby={`${id}-description`}
      >
        <div className="warning-dialog-icon" aria-hidden="true"><TriangleAlert size={22} /></div>
        <div className="warning-dialog-copy">
          <h2 id={`${id}-title`}>{title}</h2>
          <p id={`${id}-description`}>{description}</p>
        </div>
        <button ref={confirmRef} className="primary-button" type="button" disabled={presence.closing} onClick={onClose}>{t("common.understood")}</button>
      </section>
    </div>
  );
}

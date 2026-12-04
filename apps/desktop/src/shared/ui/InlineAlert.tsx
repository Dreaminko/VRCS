import { ArrowRight, Info, TriangleAlert, X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

export type InlineAlertTone = "error" | "warning" | "info";

export function InlineAlert({
  tone = "error",
  compact = false,
  icon = true,
  role,
  className,
  tooltip,
  actionLabel,
  onAction,
  onClose,
  closeLabel,
  children,
}: {
  tone?: InlineAlertTone;
  compact?: boolean;
  icon?: boolean;
  role?: "alert" | "status" | "none";
  className?: string;
  tooltip?: string;
  actionLabel?: string;
  onAction?: () => void;
  onClose?: () => void;
  closeLabel?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const resolvedRole = role === "none"
    ? undefined
    : (role ?? (tone === "error" ? "alert" : "status"));
  const classes = [
    "inline-alert",
    `is-${tone}`,
    compact ? "is-compact" : "",
    className ?? "",
  ].filter(Boolean).join(" ");

  return (
    <div className={classes} role={resolvedRole} data-tooltip={tooltip}>
      {icon && (
        <span className="inline-alert-icon" aria-hidden="true">
          {tone === "info" ? <Info size={compact ? 14 : 15} /> : <TriangleAlert size={compact ? 14 : 15} />}
        </span>
      )}
      <div className="inline-alert-body">{children}</div>
      {(actionLabel && onAction) || onClose ? (
        <div className="inline-alert-actions">
          {actionLabel && onAction && (
            <button className="inline-alert-action" type="button" onClick={onAction}>
              {actionLabel}
              <ArrowRight size={13} aria-hidden="true" />
            </button>
          )}
          {onClose && (
            <button
              className="inline-alert-close"
              type="button"
              aria-label={closeLabel ?? t("common.close")}
              onClick={onClose}
            >
              <X size={14} aria-hidden="true" />
            </button>
          )}
        </div>
      ) : null}
    </div>
  );
}

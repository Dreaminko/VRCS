import { ArrowRight, TriangleAlert, X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

export function ErrorBanner({
  error,
  retryable,
  onRetry,
  actionLabel,
  onAction,
  onSuppressForSession,
  onClose,
  children,
}: {
  error: string;
  retryable: boolean;
  onRetry: () => void;
  actionLabel?: string;
  onAction?: () => void;
  onSuppressForSession?: () => void;
  onClose: () => void;
  children?: ReactNode;
}) {
  const { t } = useTranslation();

  return (
    <div className="error-banner" role="alert">
      <div className="error-banner-body">
        <span className="error-banner-icon" aria-hidden="true">
          <TriangleAlert size={16} />
        </span>
        <div className="error-banner-message">{error}{children}</div>
      </div>
      <div className="error-banner-actions">
        {actionLabel && onAction && (
          <button
            className="error-banner-action"
            type="button"
            onClick={onAction}
          >
            {actionLabel}
            <ArrowRight size={14} aria-hidden="true" />
          </button>
        )}
        {retryable && (
          <button className="error-banner-action" type="button" onClick={onRetry}>
            {t("common.retry")}
          </button>
        )}
        {onSuppressForSession && (
          <button
            className="error-banner-action error-banner-suppress"
            type="button"
            onClick={onSuppressForSession}
          >
            {t("common.suppressErrorForSession")}
          </button>
        )}
        <button
          className="error-banner-close"
          type="button"
          aria-label={t("common.closeError")}
          onClick={onClose}
        >
          <X size={18} />
        </button>
      </div>
    </div>
  );
}

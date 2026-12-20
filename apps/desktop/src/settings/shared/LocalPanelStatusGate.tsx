import { RefreshCw } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { InlineAlert } from "../../shared/ui/InlineAlert";

export function LocalPanelStatusGate({
  ready,
  loading,
  error,
  checkingLabel,
  disabled = false,
  onRetry,
  children,
}: {
  ready: boolean;
  loading: boolean;
  error: string;
  checkingLabel: string;
  disabled?: boolean;
  onRetry?: () => Promise<unknown> | void;
  children: ReactNode;
}) {
  const { t } = useTranslation();

  if (ready) {
    return <>{children}</>;
  }

  if (!loading && error.trim()) {
    return (
      <div className="model-list-error">
        <InlineAlert tone="error" compact className="model-list-error-alert">
          {error}
        </InlineAlert>
        {onRetry && (
          <div className="model-list-error-actions">
            <button
              className="secondary-button"
              type="button"
              disabled={disabled || loading}
              onClick={() => void onRetry()}
            >
              <RefreshCw size={14} aria-hidden="true" />
              {t("common.retry")}
            </button>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className={`model-list-pending${loading ? " is-loading" : ""}`} role="status">
      <RefreshCw size={17} aria-hidden="true" />
      <span>{checkingLabel}</span>
    </div>
  );
}

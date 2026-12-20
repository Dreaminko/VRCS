import type { ReactNode } from "react";
import { LoaderCircle, SlidersHorizontal, TriangleAlert } from "lucide-react";

export type EmptyStateVariant = "empty" | "filtered" | "loading" | "error";

export interface EmptyStateAction {
  label: string;
  onClick: () => void;
  icon?: ReactNode;
  disabled?: boolean;
}

export interface EmptyStateProps {
  variant?: EmptyStateVariant;
  surface?: "default" | "learning";
  icon?: ReactNode;
  message: ReactNode;
  primaryAction?: EmptyStateAction;
  secondaryAction?: EmptyStateAction;
  className?: string;
}

function defaultIconForVariant(variant: EmptyStateVariant): ReactNode {
  switch (variant) {
    case "loading":
      return <LoaderCircle className="spinning" size={22} />;
    case "filtered":
      return <SlidersHorizontal size={22} />;
    case "error":
      return <TriangleAlert size={22} />;
    case "empty":
      return null;
  }
}

export function EmptyState({
  variant = "empty",
  surface = "default",
  icon,
  message,
  primaryAction,
  secondaryAction,
  className,
}: EmptyStateProps) {
  const role = variant === "loading" ? "status" : variant === "error" ? "alert" : undefined;
  const resolvedIcon = icon === undefined ? defaultIconForVariant(variant) : icon;
  const baseClass = surface === "learning" ? "learning-empty" : "empty-state";
  const classes = [baseClass, className].filter(Boolean).join(" ");

  return (
    <div className={classes} role={role} data-variant={variant}>
      {resolvedIcon !== null && resolvedIcon !== undefined && (
        <span className="empty-state-icon" aria-hidden="true">
          {resolvedIcon}
        </span>
      )}
      <p>{message}</p>
      {(primaryAction || secondaryAction) && (
        <div className="empty-state-actions">
          {primaryAction && (
            <button
              className="primary-button"
              type="button"
              disabled={primaryAction.disabled}
              onClick={primaryAction.onClick}
            >
              {primaryAction.icon}
              {primaryAction.label}
            </button>
          )}
          {secondaryAction && (
            <button
              className="secondary-button"
              type="button"
              disabled={secondaryAction.disabled}
              onClick={secondaryAction.onClick}
            >
              {secondaryAction.icon}
              {secondaryAction.label}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

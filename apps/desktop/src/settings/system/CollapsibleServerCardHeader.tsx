import type { ReactNode } from "react";

import { PreferenceToggle } from "../SettingsControls";
import { FeatureCollapseButton } from "../components/FeatureCollapseButton";
import { shouldToggleHeadingCollapse } from "../connections-collapse";

export interface CollapsibleServerCardHeaderProps {
  icon: ReactNode;
  titleId: string;
  title: string;
  toggleTitle: string;
  enabled: boolean;
  toggleDisabled?: boolean;
  collapsed?: boolean;
  onToggleCollapse?: () => void;
  onEnabledChange: (enabled: boolean) => void;
}

export function CollapsibleServerCardHeader({
  icon,
  titleId,
  title,
  toggleTitle,
  enabled,
  toggleDisabled = false,
  collapsed = false,
  onToggleCollapse,
  onEnabledChange,
}: CollapsibleServerCardHeaderProps) {
  const canCollapse = enabled && Boolean(onToggleCollapse);
  const expanded = enabled && !collapsed;

  return (
    <div
      className={`section-heading connections-feature-heading${canCollapse ? " is-collapsible" : ""}`}
      onClick={canCollapse ? (event) => {
        if (shouldToggleHeadingCollapse(event.target)) onToggleCollapse?.();
      } : undefined}
    >
      <div>
        {icon}
        <h3 id={titleId}>{title}</h3>
      </div>
      <div className="connections-heading-actions">
        {canCollapse && onToggleCollapse && (
          <FeatureCollapseButton
            name={title}
            expanded={expanded}
            onToggle={onToggleCollapse}
          />
        )}
        <PreferenceToggle
          title={toggleTitle}
          hideLabel
          checked={enabled}
          disabled={toggleDisabled}
          onChange={onEnabledChange}
        />
      </div>
    </div>
  );
}

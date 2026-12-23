import { ChevronDown } from "lucide-react";
import { useTranslation } from "react-i18next";

export function FeatureCollapseButton({
  name,
  expanded,
  onToggle,
}: {
  name: string;
  expanded: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const label = t(expanded ? "common.collapseNamed" : "common.expandNamed", { name });
  return (
    <button
      className="connections-collapse-button"
      type="button"
      aria-expanded={expanded}
      aria-label={label}
      data-tooltip={label}
      onClick={onToggle}
    >
      <ChevronDown className={expanded ? "expanded" : undefined} size={16} aria-hidden="true" />
    </button>
  );
}

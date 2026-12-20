import { useTranslation } from "react-i18next";

import { InlineAlert } from "../../shared/ui/InlineAlert";
import type { GgufInspection } from "../local-llama-api";
import { formatBytes } from "../settings-derived";

export function GgufInspectionCard({
  inspection,
  locale,
}: {
  inspection: GgufInspection;
  locale: string;
}) {
  const { t } = useTranslation();

  return (
    <div className="custom-llama-meta-card" role="status">
      <div className="custom-llama-meta-row">
        <strong>{inspection.display_name}</strong>
        <span>{formatBytes(inspection.total_bytes, locale)}</span>
      </div>
      <div className="model-selection-badges">
        {inspection.metadata.architecture && (
          <span className="model-selection-badge">{inspection.metadata.architecture}</span>
        )}
        {inspection.metadata.quantization && (
          <span className="model-selection-badge">{inspection.metadata.quantization}</span>
        )}
        {inspection.shard_files.length > 1 && (
          <span className="model-selection-badge">
            {t("settings.localLlama.shardCount", { count: inspection.shard_files.length })}
          </span>
        )}
        {inspection.metadata.context_length && (
          <span className="model-selection-badge">
            {t("settings.localLlama.maxContext", { tokens: inspection.metadata.context_length })}
          </span>
        )}
      </div>
      {!inspection.metadata.has_chat_template && (
        <InlineAlert tone="warning" compact>
          {t("settings.localLlama.missingChatTemplate")}
        </InlineAlert>
      )}
    </div>
  );
}

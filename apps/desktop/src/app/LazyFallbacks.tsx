import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { LoaderCircle } from "lucide-react";

import { EmptyState } from "../shared/ui/EmptyState";

export function ChatboxLoadingFallback() {
  const { t } = useTranslation();
  return (
    <div className="chatbox-loading-fallback" role="status">
      <LoaderCircle className="spinning" size={16} aria-hidden="true" />
      <span>{t("common.loading")}</span>
    </div>
  );
}

export function DialogLoadingFallback() {
  const { t } = useTranslation();
  const content = (
    <div className="api-profile-dialog-backdrop">
      <section className="api-profile-dialog dialog-loading-fallback" role="dialog" aria-modal="true" aria-label={t("common.loading")}>
        <EmptyState variant="loading" message={t("common.loading")} />
      </section>
    </div>
  );
  return typeof document !== "undefined" && document.body
    ? createPortal(content, document.body)
    : content;
}

export function CompactLoadingFallback() {
  const { t } = useTranslation();
  return (
    <div className="compact-loading-fallback" role="status">
      <LoaderCircle className="spinning" size={18} aria-hidden="true" />
      <span>{t("common.loading")}</span>
    </div>
  );
}

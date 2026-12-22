import { useTranslation } from "react-i18next";

export function ErrorDetailDisclosure({
  detail,
  className,
}: {
  detail?: string | null;
  className?: string;
}) {
  const { t } = useTranslation();
  const trimmed = detail?.trim();
  if (!trimmed) return null;
  const classes = ["error-detail-disclosure", className ?? ""].filter(Boolean).join(" ");
  return (
    <details className={classes}>
      <summary className="error-detail-summary">
        <span>{t("visionWindow.errorDetail")}</span>
        <svg
          className="error-detail-chevron"
          width="13"
          height="13"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <path d="m6 9 6 6 6-6" />
        </svg>
      </summary>
      <div className="error-detail-body">
        <code>{trimmed}</code>
      </div>
    </details>
  );
}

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
      <summary>{t("visionWindow.errorDetail")}</summary>
      <code>{trimmed}</code>
    </details>
  );
}

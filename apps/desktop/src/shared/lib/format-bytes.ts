export function formatBytes(bytes: number, locale: string): string {
  if (bytes < 1_000_000) {
    return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(Math.max(0, bytes / 1_000))} KB`;
  }
  if (bytes < 1_000_000_000) {
    return `${new Intl.NumberFormat(locale, {
      maximumFractionDigits: bytes < 100_000_000 ? 1 : 0,
    }).format(bytes / 1_000_000)} MB`;
  }
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(bytes / 1_000_000_000)} GB`;
}

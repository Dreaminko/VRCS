import type { ApiCapability } from "../../providers/types";

export type LanPinTranslate = (key: string) => string;

export type LanPinRequestState = "idle" | "requesting" | "sent" | "unsupported";

export type LanPinRequestErrorResult =
  | { unsupported: true; message: "" }
  | { unsupported: false; message: string };

export function normalizeLanFingerprint(value?: string | null): string {
  return (value ?? "").replace(/[:\s-]/g, "").toLowerCase();
}

export function capabilitiesFromLanCaps(
  caps: string[],
  fallback: ApiCapability[],
): ApiCapability[] {
  const mapped = new Set<ApiCapability>();
  for (const raw of caps) {
    const cap = raw.trim().toLowerCase();
    if (cap === "asr") mapped.add("speech_to_text");
    else if (cap === "plamo") mapped.add("text_translation");
    else if (cap === "llama") {
      mapped.add("text_generation");
      mapped.add("text_translation");
      mapped.add("image_understanding");
    }
  }
  const filtered = fallback.filter((cap) => mapped.has(cap));
  return filtered.length > 0 ? filtered : fallback;
}

export function sanitizeLanPinDigits(value: string): string {
  return value.replace(/\D/g, "").slice(0, 6);
}

function readLanPairError(err: unknown): { code?: string; detail?: string } {
  if (!err || typeof err !== "object") return {};
  const record = err as { code?: unknown; detail?: unknown };
  return {
    code: typeof record.code === "string" ? record.code : undefined,
    detail: typeof record.detail === "string" ? record.detail.trim() : undefined,
  };
}

export function mapLanPinRequestError(
  err: unknown,
  t: LanPinTranslate,
): LanPinRequestErrorResult {
  const { code, detail } = readLanPairError(err);
  if (code === "lan_pair.request_unsupported") {
    return { unsupported: true, message: "" };
  }
  const key = code === "lan_pair.rate_limited"
    ? "rate_limited"
    : code === "lan_pair.unreachable"
      ? "unreachable"
      : "failed";
  const base = t(`settings.apiManagement.lanPinErrors.${key}`);
  const message = (key === "unreachable" || key === "failed") && detail
    ? `${base} (${detail})`
    : base;
  return { unsupported: false, message };
}

export function mapLanPinClaimError(
  err: unknown,
  t: LanPinTranslate,
): string {
  const { code, detail } = readLanPairError(err);
  const key = code === "lan_pair.wrong_pin"
    ? "wrong_pin"
    : code === "lan_pair.not_active"
      ? "not_active"
      : code === "lan_pair.too_many_attempts"
        ? "too_many_attempts"
        : code === "lan_pair.invalid_pin"
          ? "invalid_pin"
          : code === "lan_pair.unreachable"
            ? "unreachable"
            : "failed";
  const base = t(`settings.apiManagement.lanPinErrors.${key}`);
  return (key === "unreachable" || key === "failed") && detail
    ? `${base} (${detail})`
    : base;
}

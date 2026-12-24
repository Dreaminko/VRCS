export type ApiErrorParams = Record<string, unknown>;

const errorsWithDiagnosticDetail = new Set([
  "audio.com_initialization_failed",
  "audio.device_in_use",
  "audio.device_task_failed",
  "audio.device_unavailable",
  "audio.permission_denied",
  "audio.process_loopback_unavailable",
  "audio.service_not_running",
  "audio.start_task_failed",
  "audio.start_thread_failed",
  "audio.start_timeout",
  "audio.unavailable",
  "audio.unsupported_format",
  "audio.unsupported_platform",
  "llm.request_failed",
  "llm.invalid_response",
  "settings.invalid",
]);

export interface ApiErrorPayload {
  code?: unknown;
  params?: unknown;
  detail?: unknown;
  field?: unknown;
}

export class ApiError extends Error {
  readonly code: string;
  readonly params: ApiErrorParams;
  readonly detail: string;
  readonly status: number;
  readonly field?: string;

  constructor(options: {
    code: string;
    params?: ApiErrorParams;
    detail: string;
    status: number;
    field?: string;
  }) {
    super(options.detail);
    this.name = "ApiError";
    this.code = options.code;
    this.params = options.params ?? {};
    this.detail = options.detail;
    this.status = options.status;
    this.field = options.field;
  }
}

export function formatApiErrorMessage(
  error: ApiError,
  localized: string,
  formatDiagnosticDetail: (detail: string) => string,
): string {
  const detail = error.detail.trim();
  if (
    !errorsWithDiagnosticDetail.has(error.code)
    || !detail
    || detail === localized.trim()
  ) {
    return localized;
  }
  return `${localized}\n${formatDiagnosticDetail(detail)}`;
}

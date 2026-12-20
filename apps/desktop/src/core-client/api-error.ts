import {
  ApiError,
  type ApiErrorParams,
  type ApiErrorPayload,
} from "../shared/protocol/api-error.ts";

export {
  ApiError,
  formatApiErrorMessage,
  type ApiErrorParams,
  type ApiErrorPayload,
} from "../shared/protocol/api-error.ts";

function isRecord(value: unknown): value is ApiErrorParams {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export async function apiErrorFromResponse(response: Response): Promise<ApiError> {
  const fallbackDetail = `${response.status} ${response.statusText}`.trim();
  const body = (await response.json().catch(() => null)) as ApiErrorPayload | null;
  return new ApiError({
    code: typeof body?.code === "string" && body.code
      ? body.code
      : "http.unexpected_response",
    params: isRecord(body?.params) ? body.params : { status: response.status },
    detail: typeof body?.detail === "string" && body.detail
      ? body.detail
      : fallbackDetail,
    status: response.status,
    field: typeof body?.field === "string" ? body.field : undefined,
  });
}

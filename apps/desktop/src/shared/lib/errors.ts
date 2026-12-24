import type { AppError, ErrorCode } from "@/entities/types";

const errorCodes: readonly ErrorCode[] = [
  "rules_load",
  "invalid_selection",
  "scan_not_found",
  "scan_task_failed",
  "cleanup_rejected",
  "cleanup_not_found",
  "cleanup_failed",
  "history_unavailable",
  "trend_unavailable",
  "reveal_rejected",
  "reveal_failed",
  "internal",
];

function isErrorCode(value: unknown): value is ErrorCode {
  return (
    typeof value === "string" &&
    (errorCodes as readonly string[]).includes(value)
  );
}

export function toAppError(cause: unknown): AppError {
  if (typeof cause === "object" && cause !== null) {
    const candidate = cause as {
      code?: unknown;
      message?: unknown;
      detail?: unknown;
    };
    if (isErrorCode(candidate.code) && typeof candidate.message === "string") {
      return {
        code: candidate.code,
        message: candidate.message,
        detail: typeof candidate.detail === "string" ? candidate.detail : null,
      };
    }
  }

  if (cause instanceof Error) {
    return { code: "internal", message: cause.message, detail: null };
  }

  if (typeof cause === "string" && cause.trim().length > 0) {
    return { code: "internal", message: cause, detail: null };
  }

  return { code: "internal", message: "发生未知错误，请重试。", detail: null };
}

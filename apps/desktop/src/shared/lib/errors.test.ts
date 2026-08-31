import { describe, expect, it } from "vitest";
import { toAppError } from "./errors";

describe("toAppError", () => {
  it("keeps structured backend errors", () => {
    const error = toAppError({
      code: "scan_not_found",
      message: "扫描会话不存在或已过期。",
      detail: "scan id: scan-1",
    });

    expect(error).toEqual({
      code: "scan_not_found",
      message: "扫描会话不存在或已过期。",
      detail: "scan id: scan-1",
    });
  });

  it("wraps plain errors and strings as internal errors", () => {
    expect(toAppError(new Error("boom"))).toEqual({
      code: "internal",
      message: "boom",
      detail: null,
    });
    expect(toAppError("拒绝访问")).toEqual({
      code: "internal",
      message: "拒绝访问",
      detail: null,
    });
  });

  it("keeps reveal error codes structured", () => {
    const error = toAppError({
      code: "reveal_failed",
      message: "该位置已不存在，可能已被清理或移动。",
      detail: "path no longer exists",
    });

    expect(error).toEqual({
      code: "reveal_failed",
      message: "该位置已不存在，可能已被清理或移动。",
      detail: "path no longer exists",
    });
  });

  it("falls back to a readable message for unknown values", () => {
    expect(toAppError(null).message).toBe("发生未知错误，请重试。");
    expect(toAppError({ code: "unknown", message: "x" }).code).toBe("internal");
  });
});

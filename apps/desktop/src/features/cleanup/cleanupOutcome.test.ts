import { describe, expect, it } from "vitest";
import type { CleanupResult } from "@/entities/types";
import { cleanupOutcome } from "./cleanupOutcome";

const result: CleanupResult = {
  planId: "plan-1",
  moved: [],
  failed: [],
  totalMovedBytes: 0,
};

describe("cleanupOutcome", () => {
  it("only exposes an outcome after cleanup execution finishes", () => {
    expect(cleanupOutcome("idle", null)).toBeNull();
    expect(cleanupOutcome("planning", null)).toBeNull();
    expect(cleanupOutcome("confirming", null)).toBeNull();
    expect(cleanupOutcome("executing", null)).toBeNull();
    expect(cleanupOutcome("error", null)).toBeNull();
    expect(cleanupOutcome("done", null)).toBeNull();
  });

  it("reports the number of failed items for a finished cleanup", () => {
    expect(cleanupOutcome("done", result)).toEqual({ failedCount: 0 });
    expect(
      cleanupOutcome("done", {
        ...result,
        failed: [
          {
            ruleId: "cache",
            name: "cache",
            path: "/tmp/cache",
            message: "路径已变化",
          },
        ],
      }),
    ).toEqual({ failedCount: 1 });
  });
});

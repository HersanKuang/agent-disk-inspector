import { describe, expect, it } from "vitest";
import type { AppError, CleanupPlan, CleanupResult } from "@/entities/types";
import {
  cleanupReducer,
  initialCleanupState,
  shouldResetCleanupForScan,
} from "./cleanupMachine";

const plan: CleanupPlan = {
  planId: "plan-1",
  scanId: "scan-1",
  createdAt: "2026-01-01T00:00:00Z",
  items: [],
  totalAllocatedBytes: 4096,
};

const result: CleanupResult = {
  planId: "plan-1",
  moved: [],
  failed: [],
  totalMovedBytes: 0,
};

const failure: AppError = {
  code: "cleanup_rejected",
  message: "清理计划未通过校验，请重新扫描后再试。",
  detail: "symlink",
};

describe("cleanupReducer", () => {
  it("moves from idle to planning to confirming", () => {
    const planning = cleanupReducer(initialCleanupState, {
      type: "plan_requested",
    });
    expect(planning.phase).toBe("planning");

    const confirming = cleanupReducer(planning, { type: "plan_ready", plan });
    expect(confirming.phase).toBe("confirming");
    expect(confirming.plan).toEqual(plan);
  });

  it("returns to idle with an error when planning fails", () => {
    const planning = cleanupReducer(initialCleanupState, {
      type: "plan_requested",
    });
    const failed = cleanupReducer(planning, {
      type: "plan_failed",
      error: failure,
    });
    expect(failed.phase).toBe("idle");
    expect(failed.error).toEqual(failure);
  });

  it("executes only from confirming and records the result", () => {
    const confirming = cleanupReducer(
      cleanupReducer(initialCleanupState, { type: "plan_requested" }),
      { type: "plan_ready", plan },
    );
    const executing = cleanupReducer(confirming, {
      type: "execute_requested",
    });
    expect(executing.phase).toBe("executing");

    const done = cleanupReducer(executing, { type: "executed", result });
    expect(done.phase).toBe("done");
    expect(done.result).toEqual(result);
  });

  it("keeps the plan and error when execution fails", () => {
    const confirming = cleanupReducer(
      cleanupReducer(initialCleanupState, { type: "plan_requested" }),
      { type: "plan_ready", plan },
    );
    const executing = cleanupReducer(confirming, {
      type: "execute_requested",
    });
    const failed = cleanupReducer(executing, {
      type: "execute_failed",
      error: failure,
    });

    expect(failed.phase).toBe("error");
    expect(failed.plan).toEqual(plan);
    expect(failed.error).toEqual(failure);
  });

  it("resets back to the initial state", () => {
    const confirming = cleanupReducer(
      cleanupReducer(initialCleanupState, { type: "plan_requested" }),
      { type: "plan_ready", plan },
    );
    expect(cleanupReducer(confirming, { type: "reset" })).toEqual(
      initialCleanupState,
    );
  });
});

describe("shouldResetCleanupForScan", () => {
  it("does not reset when cleanup phase advances within the same scan", () => {
    expect(shouldResetCleanupForScan("scan-1", "scan-1", "planning")).toBe(
      false,
    );
    expect(shouldResetCleanupForScan("scan-1", "scan-1", "confirming")).toBe(
      false,
    );
    expect(shouldResetCleanupForScan("scan-1", "scan-1", "executing")).toBe(
      false,
    );
    expect(shouldResetCleanupForScan("scan-1", "scan-1", "error")).toBe(false);
  });

  it("resets when a new scan report replaces the tracked scan", () => {
    expect(shouldResetCleanupForScan("scan-1", "scan-2", "idle")).toBe(true);
    expect(shouldResetCleanupForScan(null, "scan-2", "planning")).toBe(true);
  });

  it("keeps a finished cleanup result visible across scan changes", () => {
    expect(shouldResetCleanupForScan("scan-1", "scan-2", "done")).toBe(false);
  });
});

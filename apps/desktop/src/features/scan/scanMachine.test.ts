import { describe, expect, it } from "vitest";
import type {
  AppError,
  ScanProgress,
  ScanReport,
  ScanStatusSnapshot,
} from "@/entities/types";
import {
  decideScanReconcile,
  initialScanState,
  scanReducer,
  type ScanState,
} from "./scanMachine";

function report(scanId: string, cancelled = false): ScanReport {
  return {
    scanId,
    startedAt: "2026-01-01T00:00:00Z",
    finishedAt: "2026-01-01T00:00:01Z",
    durationMs: 1000,
    retainedFinishedAt: "2026-01-01T00:00:02Z",
    retainedDurationMs: 250,
    cancelled,
    totalLogicalBytes: 0,
    totalAllocatedBytes: 0,
    totalFiles: 0,
    totalDirectories: 0,
    ruleCount: 1,
    matchedGroupCount: 0,
    groups: [],
    issues: [],
    targets: [],
    retained: [],
    issuesSuppressed: 0,
  };
}

function progress(scanId: string, completedRules = 0): ScanProgress {
  return {
    scanId,
    currentRuleId: "cache",
    currentRuleName: "Cache",
    completedRules,
    totalRules: 2,
    filesSeen: 3,
    bytesSeen: 4096,
  };
}

const failure: AppError = {
  code: "scan_task_failed",
  message: "扫描任务异常中止，请重试。",
  detail: "join error",
};

function scanningState(scanId: string): ScanState {
  const starting = scanReducer(initialScanState, { type: "scan_requested" });
  return scanReducer(starting, { type: "scan_started", scanId });
}

describe("scanReducer", () => {
  it("starts idle and moves through starting to scanning", () => {
    expect(initialScanState.phase).toBe("idle");

    const starting = scanReducer(initialScanState, { type: "scan_requested" });
    expect(starting.phase).toBe("starting");
    expect(starting.scanId).toBeNull();

    const scanning = scanReducer(starting, {
      type: "scan_started",
      scanId: "scan-1",
    });
    expect(scanning.phase).toBe("scanning");
    expect(scanning.scanId).toBe("scan-1");
  });

  it("accepts progress only for the active scan", () => {
    const state = scanReducer(scanningState("scan-1"), {
      type: "progress",
      progress: progress("scan-1", 1),
    });
    expect(state.progress?.completedRules).toBe(1);

    const stale = scanReducer(state, {
      type: "progress",
      progress: progress("scan-old", 2),
    });
    expect(stale.progress?.completedRules).toBe(1);
  });

  it("moves to report on matching finished event and ignores stale ones", () => {
    const scanning = scanningState("scan-1");

    const stale = scanReducer(scanning, {
      type: "finished",
      report: report("scan-old"),
    });
    expect(stale.phase).toBe("scanning");

    const finished = scanReducer(scanning, {
      type: "finished",
      report: report("scan-1"),
    });
    expect(finished.phase).toBe("report");
    expect(finished.report?.scanId).toBe("scan-1");
    expect(finished.progress).toBeNull();
  });

  it("keeps cancelled reports in the report phase", () => {
    const finished = scanReducer(scanningState("scan-1"), {
      type: "finished",
      report: report("scan-1", true),
    });
    expect(finished.phase).toBe("report");
    expect(finished.report?.cancelled).toBe(true);
  });

  it("records task failures for the active scan only", () => {
    const scanning = scanningState("scan-1");

    const stale = scanReducer(scanning, {
      type: "failed",
      scanId: "scan-old",
      error: failure,
    });
    expect(stale.phase).toBe("scanning");

    const failed = scanReducer(scanning, {
      type: "failed",
      scanId: "scan-1",
      error: failure,
    });
    expect(failed.phase).toBe("error");
    expect(failed.error).toEqual(failure);
  });

  it("handles start failures and cancel failures separately", () => {
    const starting = scanReducer(initialScanState, { type: "scan_requested" });
    const failed = scanReducer(starting, {
      type: "start_failed",
      error: failure,
    });
    expect(failed.phase).toBe("error");

    const scanning = scanReducer(scanningState("scan-1"), {
      type: "cancel_failed",
      error: failure,
    });
    expect(scanning.phase).toBe("scanning");
    expect(scanning.error).toEqual(failure);
  });

  it("dismisses errors without changing the scan phase", () => {
    const scanning = scanReducer(scanningState("scan-1"), {
      type: "cancel_failed",
      error: failure,
    });
    const dismissed = scanReducer(scanning, { type: "dismiss_error" });
    expect(dismissed.error).toBeNull();
    expect(dismissed.phase).toBe("scanning");
  });

  it("resets a finished report back to idle", () => {
    const finished = scanReducer(scanningState("scan-1"), {
      type: "finished",
      report: report("scan-1"),
    });
    expect(scanReducer(finished, { type: "scan_reset" })).toEqual(
      initialScanState,
    );
  });
});

describe("decideScanReconcile", () => {
  it("keeps waiting while the backend session is still running", () => {
    const snapshot: ScanStatusSnapshot = { status: "running", error: null };
    expect(decideScanReconcile(snapshot)).toEqual({ type: "wait" });
  });

  it("fetches the stored report for completed or cancelled sessions", () => {
    expect(decideScanReconcile({ status: "completed", error: null })).toEqual({
      type: "fetch_report",
    });
    expect(decideScanReconcile({ status: "cancelled", error: null })).toEqual({
      type: "fetch_report",
    });
  });

  it("fails with the stored error or a fallback for failed sessions", () => {
    expect(decideScanReconcile({ status: "failed", error: failure })).toEqual({
      type: "fail",
      error: failure,
    });
    expect(decideScanReconcile({ status: "failed", error: null })).toEqual({
      type: "fail",
      error: {
        code: "scan_task_failed",
        message: "扫描任务异常中止，请重试。",
        detail: null,
      },
    });
  });
});

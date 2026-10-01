import type {
  AppError,
  ScanProgress,
  ScanReport,
  ScanStatusSnapshot,
} from "@/entities/types";

export type ScanPhase = "idle" | "starting" | "scanning" | "report" | "error";

export interface ScanState {
  phase: ScanPhase;
  scanId: string | null;
  progress: ScanProgress | null;
  report: ScanReport | null;
  error: AppError | null;
}

export const initialScanState: ScanState = {
  phase: "idle",
  scanId: null,
  progress: null,
  report: null,
  error: null,
};

export type ScanAction =
  | { type: "scan_requested" }
  | { type: "scan_started"; scanId: string }
  | { type: "start_failed"; error: AppError }
  | { type: "progress"; progress: ScanProgress }
  | { type: "finished"; report: ScanReport }
  | { type: "failed"; scanId: string; error: AppError }
  | { type: "cancel_failed"; error: AppError }
  | { type: "dismiss_error" }
  | { type: "scan_reset" };

export type ScanReconcileDecision =
  | { type: "wait" }
  | { type: "fetch_report" }
  | { type: "fail"; error: AppError };

const fallbackScanFailure: AppError = {
  code: "scan_task_failed",
  message: "扫描任务异常中止，请重试。",
  detail: null,
};

/// 事件丢失或延迟时，依据后端会话状态决定是否补取报告或结束扫描。
export function decideScanReconcile(
  snapshot: ScanStatusSnapshot,
): ScanReconcileDecision {
  switch (snapshot.status) {
    case "completed":
    case "cancelled":
      return { type: "fetch_report" };
    case "failed":
      return { type: "fail", error: snapshot.error ?? fallbackScanFailure };
    default:
      return { type: "wait" };
  }
}

export function scanReducer(state: ScanState, action: ScanAction): ScanState {
  switch (action.type) {
    case "scan_requested":
      return {
        phase: "starting",
        scanId: null,
        progress: null,
        report: null,
        error: null,
      };

    case "scan_started":
      if (state.phase !== "starting") return state;
      return { ...state, phase: "scanning", scanId: action.scanId };

    case "start_failed":
      if (state.phase !== "starting") return state;
      return { ...state, phase: "error", error: action.error };

    case "progress":
      if (
        state.phase !== "scanning" ||
        state.scanId !== action.progress.scanId
      ) {
        return state;
      }
      return { ...state, progress: action.progress };

    case "finished":
      if (state.phase !== "scanning" || state.scanId !== action.report.scanId) {
        return state;
      }
      return {
        phase: "report",
        scanId: state.scanId,
        progress: null,
        report: action.report,
        error: null,
      };

    case "failed":
      if (state.phase !== "scanning" || state.scanId !== action.scanId) {
        return state;
      }
      return { ...state, phase: "error", progress: null, error: action.error };

    case "cancel_failed":
      return { ...state, error: action.error };

    case "dismiss_error":
      return { ...state, error: null };

    case "scan_reset":
      return initialScanState;

    default:
      return state;
  }
}

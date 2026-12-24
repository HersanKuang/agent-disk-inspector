import type { AppError, CleanupPlan, CleanupResult } from "@/entities/types";

export type CleanupPhase =
  | "idle"
  | "planning"
  | "confirming"
  | "executing"
  | "done"
  | "error";

export interface CleanupState {
  phase: CleanupPhase;
  plan: CleanupPlan | null;
  result: CleanupResult | null;
  error: AppError | null;
}

export const initialCleanupState: CleanupState = {
  phase: "idle",
  plan: null,
  result: null,
  error: null,
};

export type CleanupAction =
  | { type: "plan_requested" }
  | { type: "plan_ready"; plan: CleanupPlan }
  | { type: "plan_failed"; error: AppError }
  | { type: "execute_requested" }
  | { type: "executed"; result: CleanupResult }
  | { type: "execute_failed"; error: AppError }
  | { type: "dismiss_error" }
  | { type: "reset" };

export function cleanupReducer(
  state: CleanupState,
  action: CleanupAction,
): CleanupState {
  switch (action.type) {
    case "plan_requested":
      return { phase: "planning", plan: null, result: null, error: null };

    case "plan_ready":
      if (state.phase !== "planning") return state;
      return {
        phase: "confirming",
        plan: action.plan,
        result: null,
        error: null,
      };

    case "plan_failed":
      if (state.phase !== "planning") return state;
      return { phase: "idle", plan: null, result: null, error: action.error };

    case "execute_requested":
      if (state.phase !== "confirming" || !state.plan) return state;
      return { ...state, phase: "executing", error: null };

    case "executed":
      if (state.phase !== "executing") return state;
      return {
        phase: "done",
        plan: state.plan,
        result: action.result,
        error: null,
      };

    case "execute_failed":
      if (state.phase !== "executing") return state;
      return {
        phase: "error",
        plan: state.plan,
        result: null,
        error: action.error,
      };

    case "dismiss_error":
      return { ...state, error: null };

    case "reset":
      return initialCleanupState;

    default:
      return state;
  }
}

/**
 * 仅在扫描报告切换时重置清理流程；同一扫描内的阶段推进（planning / confirming /
 * executing / error）不会重置，展示清理结果（done）时也保留弹窗由用户关闭。
 */
export function shouldResetCleanupForScan(
  trackedScanId: string | null | undefined,
  nextScanId: string | null,
  phase: CleanupPhase,
): boolean {
  return trackedScanId !== nextScanId && phase !== "done";
}

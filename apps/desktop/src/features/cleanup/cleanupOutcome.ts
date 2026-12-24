import type { CleanupResult } from "@/entities/types";
import type { CleanupPhase } from "./cleanupMachine";

export interface CleanupOutcome {
  failedCount: number;
}

/// 清理执行完成后进入结果页；失败项只用于展示提示，不再让旧清理流程阻挡页面切换。
export function cleanupOutcome(
  phase: CleanupPhase,
  result: CleanupResult | null,
): CleanupOutcome | null {
  if (phase !== "done" || !result) return null;
  return { failedCount: result.failed.length };
}

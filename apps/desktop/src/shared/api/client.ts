import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppOverview,
  CleanupHistoryEntry,
  CleanupPlan,
  CleanupResult,
  ScanFailure,
  ScanProgress,
  ScanReport,
  ScanStatusSnapshot,
  ScanTrendEntry,
  StartScanResponse,
} from "@/entities/types";

const isTauriRuntime =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const previewOverview: AppOverview = {
  appVersion: "0.1.0",
  platform: { os: "web-preview", arch: "browser", supportsTrash: false },
  scanTools: ["Codex", "Qoder", "WorkBuddy", "CodeBuddy", "Trae CN", "豆包"],
  scanIssueCount: 0,
  apps: [
    { id: "codex", name: "Codex", iconDataUrl: null, confidence: "curated" },
    { id: "qoder", name: "Qoder", iconDataUrl: null, confidence: "curated" },
    {
      id: "workbuddy",
      name: "WorkBuddy",
      iconDataUrl: null,
      confidence: "curated",
    },
    {
      id: "codebuddy",
      name: "CodeBuddy",
      iconDataUrl: null,
      confidence: "curated",
    },
    {
      id: "trae-cn",
      name: "Trae CN",
      iconDataUrl: null,
      confidence: "curated",
    },
    { id: "doubao", name: "豆包", iconDataUrl: null, confidence: "curated" },
  ],
};

export async function getAppOverview(): Promise<AppOverview> {
  if (!isTauriRuntime) return previewOverview;
  return invoke<AppOverview>("get_app_overview");
}

export async function startScan(appIds: string[]): Promise<StartScanResponse> {
  if (!isTauriRuntime) {
    throw new Error("扫描命令需要在 Tauri 桌面应用中运行。");
  }
  return invoke<StartScanResponse>("start_scan", { appIds });
}

export async function cancelScan(scanId: string): Promise<void> {
  if (!isTauriRuntime) return;
  await invoke("cancel_scan", { scanId });
}

export async function getScanStatus(
  scanId: string,
): Promise<ScanStatusSnapshot> {
  if (!isTauriRuntime) {
    throw new Error("扫描状态查询需要在 Tauri 桌面应用中运行。");
  }
  return invoke<ScanStatusSnapshot>("get_scan_status", { scanId });
}

export async function getScanReport(scanId: string): Promise<ScanReport> {
  if (!isTauriRuntime) {
    throw new Error("扫描报告读取需要在 Tauri 桌面应用中运行。");
  }
  return invoke<ScanReport>("get_scan_report", { scanId });
}

export async function planCleanup(
  scanId: string,
  targetIds: string[],
): Promise<CleanupPlan> {
  if (!isTauriRuntime) {
    throw new Error("清理命令需要在 Tauri 桌面应用中运行。");
  }
  return invoke<CleanupPlan>("plan_cleanup", { scanId, targetIds });
}

export async function executeCleanup(planId: string): Promise<CleanupResult> {
  if (!isTauriRuntime) {
    throw new Error("清理命令需要在 Tauri 桌面应用中运行。");
  }
  return invoke<CleanupResult>("execute_cleanup", { planId });
}

export async function getCleanupHistory(): Promise<CleanupHistoryEntry[]> {
  if (!isTauriRuntime) return [];
  return invoke<CleanupHistoryEntry[]>("get_cleanup_history");
}

export async function getScanTrends(): Promise<ScanTrendEntry[]> {
  if (!isTauriRuntime) return [];
  return invoke<ScanTrendEntry[]>("get_scan_trends");
}

export async function revealScanNode(
  scanId: string,
  nodeId: string,
): Promise<void> {
  if (!isTauriRuntime) {
    throw new Error("在访达中显示需要在 Tauri 桌面应用中运行。");
  }
  await invoke("reveal_scan_node", { scanId, nodeId });
}

export async function revealRetainedNode(
  scanId: string,
  path: string,
): Promise<void> {
  if (!isTauriRuntime) {
    throw new Error("在访达中显示需要在 Tauri 桌面应用中运行。");
  }
  await invoke("reveal_retained_node", { scanId, path });
}

export async function listenForScanProgress(
  handler: (progress: ScanProgress) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime) return () => undefined;
  return listen<ScanProgress>("scan-progress", (event) =>
    handler(event.payload),
  );
}

export async function listenForScanFinished(
  handler: (report: ScanReport) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime) return () => undefined;
  return listen<ScanReport>("scan-finished", (event) => handler(event.payload));
}

export async function listenForScanFailed(
  handler: (failure: ScanFailure) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime) return () => undefined;
  return listen<ScanFailure>("scan-failed", (event) => handler(event.payload));
}

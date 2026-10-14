import type { RiskLevel, ScanApp, ScanReport } from "@/entities/types";

export type RankingKind = "cleanable" | "retained";
export type RankingFilter = "all" | "cleanable" | "retained";

export interface RankingRow {
  key: string;
  kind: RankingKind;
  focusId: string;
  name: string;
  subtitle: string;
  risk: RiskLevel | null;
  bytes: number;
  fileCount: number;
  share: number;
  path: string;
}

export interface RankingData {
  rows: RankingRow[];
  totalBytes: number;
  cleanableCount: number;
  retainedCount: number;
}

/**
 * 由当前扫描报告构建占用排行：合并可清理扫描项与建议保留项，按实际占用降序。
 * 仅做只读展示，不改变任何勾选状态。
 */
export function buildRanking(
  report: Pick<ScanReport, "groups" | "retained">,
  apps: readonly ScanApp[],
): RankingData {
  const appNames = new Map(apps.map((app) => [app.id, app.name]));
  const rows: RankingRow[] = [];

  for (const group of report.groups) {
    const appName = appNames.get(group.appId) ?? group.category;
    rows.push({
      key: `cleanable:${group.tree.id}`,
      kind: "cleanable",
      focusId: group.tree.id,
      name: group.name,
      subtitle: appName,
      risk: group.risk,
      bytes: group.tree.allocatedBytes,
      fileCount: group.fileCount,
      share: 0,
      path: group.path,
    });
  }

  for (const item of report.retained) {
    const appName = appNames.get(item.appId) ?? item.category;
    rows.push({
      key: `retained:${item.id}`,
      kind: "retained",
      focusId: item.path,
      name: item.name,
      subtitle: item.purpose ? `${appName} · ${item.purpose}` : appName,
      risk: null,
      bytes: item.allocatedBytes,
      fileCount: item.fileCount,
      share: 0,
      path: item.path,
    });
  }

  const totalBytes = rows.reduce(
    (total, row) => total + Math.max(0, row.bytes),
    0,
  );
  for (const row of rows) {
    row.share = totalBytes > 0 ? Math.max(0, row.bytes) / totalBytes : 0;
  }
  rows.sort(
    (left, right) =>
      right.bytes - left.bytes ||
      left.name.localeCompare(right.name, "zh-CN") ||
      left.key.localeCompare(right.key),
  );

  return {
    rows,
    totalBytes,
    cleanableCount: report.groups.length,
    retainedCount: report.retained.length,
  };
}

export function filterRankingRows(
  rows: readonly RankingRow[],
  filter: RankingFilter,
): RankingRow[] {
  if (filter === "all") return [...rows];
  return rows.filter((row) => row.kind === filter);
}

export function formatShare(share: number): string {
  if (!Number.isFinite(share) || share <= 0) return "0%";
  const percent = Math.min(100, share * 100);
  if (percent < 0.1) return "<0.1%";
  if (percent >= 10) return `${Math.round(percent)}%`;
  return `${percent.toFixed(1)}%`;
}

import type { ScanTrendEntry } from "@/entities/types";
import { formatBytes } from "@/shared/lib/format";

export const TREND_RECENT_LIMIT = 12;

export interface TrendAppChange {
  appId: string;
  bytes: number;
  previousBytes: number | null;
  delta: number | null;
  /** 与 recent 一一对应：该应用在每次扫描中的占用字节数，缺失记为 0。 */
  series: number[];
}

export interface TrendSummary {
  recent: ScanTrendEntry[];
  latest: ScanTrendEntry | null;
  previous: ScanTrendEntry | null;
  totalDelta: number | null;
  totalDeltaRatio: number | null;
  maxTotalBytes: number;
  appChanges: TrendAppChange[];
}

/**
 * 由按时间顺序排列的趋势摘要生成视图数据：只取最近 limit 条，并比较最近两次扫描。
 * 应用变化列表包含最近两次扫描中任一次出现的应用（已消失的应用按 0 计算，便于解释总占用下降）。
 */
export function buildTrendSummary(
  entries: readonly ScanTrendEntry[],
  limit: number = TREND_RECENT_LIMIT,
): TrendSummary {
  const safeLimit = Math.max(1, Math.floor(limit));
  const recent = entries.slice(-safeLimit);
  const latest = recent.length > 0 ? recent[recent.length - 1] : null;
  const previous = recent.length > 1 ? recent[recent.length - 2] : null;
  const totalDelta =
    latest !== null && previous !== null
      ? latest.totalBytes - previous.totalBytes
      : null;
  const totalDeltaRatio =
    totalDelta !== null && previous !== null && previous.totalBytes > 0
      ? totalDelta / previous.totalBytes
      : null;
  const maxTotalBytes = recent.reduce(
    (maximum, entry) => Math.max(maximum, entry.totalBytes),
    0,
  );

  const latestApps = new Map(
    (latest?.apps ?? []).map((app) => [app.appId, app.bytes]),
  );
  const previousApps = new Map(
    (previous?.apps ?? []).map((app) => [app.appId, app.bytes]),
  );
  const appIds = new Set<string>([
    ...(latest ? latest.apps.map((app) => app.appId) : []),
    ...(previous ? previous.apps.map((app) => app.appId) : []),
  ]);

  const appChanges: TrendAppChange[] = [];
  for (const appId of appIds) {
    const bytes = latestApps.get(appId) ?? 0;
    const previousBytes = previous ? (previousApps.get(appId) ?? 0) : null;
    if (bytes === 0 && (previousBytes ?? 0) === 0) continue;
    const series = recent.map(
      (entry) => entry.apps.find((app) => app.appId === appId)?.bytes ?? 0,
    );
    appChanges.push({
      appId,
      bytes,
      previousBytes,
      delta: previousBytes === null ? null : bytes - previousBytes,
      series,
    });
  }
  appChanges.sort(
    (left, right) =>
      (right.delta ?? right.bytes) - (left.delta ?? left.bytes) ||
      right.bytes - left.bytes ||
      left.appId.localeCompare(right.appId),
  );

  return {
    recent,
    latest,
    previous,
    totalDelta,
    totalDeltaRatio,
    maxTotalBytes,
    appChanges,
  };
}

export function formatSignedBytes(delta: number): string {
  if (!Number.isFinite(delta) || delta === 0) return "0 B";
  const sign = delta > 0 ? "+" : "-";
  return `${sign}${formatBytes(Math.abs(delta))}`;
}

export function formatDeltaRatio(ratio: number | null): string {
  if (ratio === null || !Number.isFinite(ratio) || ratio === 0) return "0%";
  const percent = ratio * 100;
  const sign = percent > 0 ? "+" : "-";
  const magnitude = Math.abs(percent);
  if (magnitude < 0.1) return `${sign}<0.1%`;
  return `${sign}${magnitude >= 100 ? Math.round(magnitude) : magnitude.toFixed(1)}%`;
}

export function formatShortDate(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return `${date.getMonth() + 1}/${date.getDate()}`;
}

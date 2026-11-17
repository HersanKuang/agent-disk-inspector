import type { CleanupHistoryEntry } from "@/entities/types";

export interface CleanupHistorySummary {
  batchCount: number;
  movedItemCount: number;
  failedItemCount: number;
  totalMovedBytes: number;
}

export interface CleanupHistoryDayGroup {
  key: string;
  label: string;
  entries: CleanupHistoryEntry[];
}

const UNKNOWN_DAY_KEY = "unknown";

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

function localDayKey(date: Date): string {
  return `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
}

function localDayStart(date: Date): number {
  return new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate(),
  ).getTime();
}

export function summarizeCleanupHistory(
  entries: readonly CleanupHistoryEntry[],
): CleanupHistorySummary {
  return entries.reduce<CleanupHistorySummary>(
    (summary, entry) => ({
      batchCount: summary.batchCount + 1,
      movedItemCount: summary.movedItemCount + entry.movedCount,
      failedItemCount: summary.failedItemCount + entry.failedCount,
      totalMovedBytes: summary.totalMovedBytes + entry.totalMovedBytes,
    }),
    {
      batchCount: 0,
      movedItemCount: 0,
      failedItemCount: 0,
      totalMovedBytes: 0,
    },
  );
}

/**
 * 按本地日期分组，保持输入顺序（后端已按完成时间倒序）；无法解析的时间统一放到末尾。
 */
export function groupCleanupHistoryByDay(
  entries: readonly CleanupHistoryEntry[],
  now: Date = new Date(),
): CleanupHistoryDayGroup[] {
  const groups: CleanupHistoryDayGroup[] = [];
  const byKey = new Map<string, CleanupHistoryDayGroup>();
  const unknownEntries: CleanupHistoryEntry[] = [];
  const todayStart = localDayStart(now);
  const yesterdayStart = localDayStart(
    new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1),
  );

  for (const entry of entries) {
    const date = new Date(entry.finishedAt);
    if (Number.isNaN(date.getTime())) {
      unknownEntries.push(entry);
      continue;
    }
    const key = localDayKey(date);
    let group = byKey.get(key);
    if (!group) {
      const dayStart = localDayStart(date);
      const label =
        dayStart === todayStart
          ? "今天"
          : dayStart === yesterdayStart
            ? "昨天"
            : `${date.getFullYear()}年${date.getMonth() + 1}月${date.getDate()}日`;
      group = { key, label, entries: [] };
      byKey.set(key, group);
      groups.push(group);
    }
    group.entries.push(entry);
  }

  if (unknownEntries.length > 0) {
    groups.push({
      key: UNKNOWN_DAY_KEY,
      label: "时间未知",
      entries: unknownEntries,
    });
  }
  return groups;
}

export function formatHistoryClock(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
}

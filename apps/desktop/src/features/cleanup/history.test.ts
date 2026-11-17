import { describe, expect, it } from "vitest";
import type { CleanupHistoryEntry } from "@/entities/types";
import {
  formatHistoryClock,
  groupCleanupHistoryByDay,
  summarizeCleanupHistory,
} from "./history";

function entry(
  id: string,
  finishedAt: Date | string,
  movedCount = 1,
  failedCount = 0,
  totalMovedBytes = 4096,
): CleanupHistoryEntry {
  return {
    id,
    finishedAt:
      finishedAt instanceof Date ? finishedAt.toISOString() : finishedAt,
    movedCount,
    failedCount,
    totalMovedBytes,
    items: [],
  };
}

describe("summarizeCleanupHistory", () => {
  it("sums batches, counts and moved bytes", () => {
    const summary = summarizeCleanupHistory([
      entry("a", "2026-12-23T06:00:00Z", 2, 0, 1024),
      entry("b", "2026-12-22T06:00:00Z", 3, 1, 2048),
    ]);

    expect(summary).toEqual({
      batchCount: 2,
      movedItemCount: 5,
      failedItemCount: 1,
      totalMovedBytes: 3072,
    });
  });

  it("returns zeros for empty history", () => {
    expect(summarizeCleanupHistory([])).toEqual({
      batchCount: 0,
      movedItemCount: 0,
      failedItemCount: 0,
      totalMovedBytes: 0,
    });
  });
});

describe("groupCleanupHistoryByDay", () => {
  const now = new Date(2026, 11, 23, 10, 0);

  it("labels today, yesterday and older dates and preserves order", () => {
    const today = entry("today", new Date(2026, 11, 23, 9, 30));
    const todayEarlier = entry("today-2", new Date(2026, 11, 23, 8, 0));
    const yesterday = entry("yesterday", new Date(2026, 11, 22, 23, 50));
    const older = entry("older", new Date(2026, 11, 18, 14, 32));

    const groups = groupCleanupHistoryByDay(
      [today, todayEarlier, yesterday, older],
      now,
    );

    expect(groups.map((group) => group.label)).toEqual([
      "今天",
      "昨天",
      "2026年12月18日",
    ]);
    expect(groups[0].entries.map((item) => item.id)).toEqual([
      "today",
      "today-2",
    ]);
    expect(groups[1].entries[0].id).toBe("yesterday");
    expect(groups[2].entries[0].id).toBe("older");
  });

  it("groups unknown timestamps at the end", () => {
    const valid = entry("valid", new Date(2026, 11, 23, 9, 0));
    const invalid = entry("invalid", "not-a-date");

    const groups = groupCleanupHistoryByDay([valid, invalid], now);

    expect(groups.map((group) => group.key)).toEqual(["2026-12-23", "unknown"]);
    expect(groups[1].label).toBe("时间未知");
    expect(groups[1].entries[0].id).toBe("invalid");
  });
});

describe("formatHistoryClock", () => {
  it("formats local hour and minute", () => {
    expect(
      formatHistoryClock(new Date(2026, 11, 23, 14, 5).toISOString()),
    ).toBe("14:05");
  });

  it("returns an empty string for invalid input", () => {
    expect(formatHistoryClock("not-a-date")).toBe("");
  });
});

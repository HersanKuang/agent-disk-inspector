import { describe, expect, it } from "vitest";
import type { ScanTrendEntry } from "@/entities/types";
import {
  TREND_RECENT_LIMIT,
  buildTrendSummary,
  formatDeltaRatio,
  formatShortDate,
  formatSignedBytes,
} from "./trend";

function entry(
  id: string,
  totalBytes: number,
  apps: Array<[string, number]>,
  finishedAt = "2026-12-23T00:00:00Z",
): ScanTrendEntry {
  return {
    id,
    finishedAt,
    totalBytes,
    cleanableBytes: totalBytes,
    retainedBytes: 0,
    apps: apps.map(([appId, bytes]) => ({ appId, bytes })),
  };
}

describe("buildTrendSummary", () => {
  it("returns an empty summary for no entries", () => {
    expect(buildTrendSummary([])).toEqual({
      recent: [],
      latest: null,
      previous: null,
      totalDelta: null,
      totalDeltaRatio: null,
      maxTotalBytes: 0,
      appChanges: [],
    });
  });

  it("compares the latest scan with the previous one and explains app changes", () => {
    const entries = [
      entry("s1", 1000, [
        ["codex", 700],
        ["doubao", 300],
      ]),
      entry("s2", 1600, [
        ["codex", 900],
        ["doubao", 400],
        ["qoder", 300],
      ]),
    ];

    const summary = buildTrendSummary(entries);

    expect(summary.latest?.id).toBe("s2");
    expect(summary.previous?.id).toBe("s1");
    expect(summary.totalDelta).toBe(600);
    expect(summary.totalDeltaRatio).toBeCloseTo(0.6);
    expect(summary.maxTotalBytes).toBe(1600);
    expect(
      summary.appChanges.map((change) => [
        change.appId,
        change.bytes,
        change.previousBytes,
        change.delta,
      ]),
    ).toEqual([
      ["qoder", 300, 0, 300],
      ["codex", 900, 700, 200],
      ["doubao", 400, 300, 100],
    ]);
    expect(summary.appChanges[0].series).toEqual([0, 300]);
  });

  it("includes apps that disappeared since the previous scan with a negative delta", () => {
    const summary = buildTrendSummary([
      entry("s1", 1000, [
        ["codex", 600],
        ["doubao", 400],
      ]),
      entry("s2", 700, [["codex", 700]]),
    ]);

    const disappeared = summary.appChanges.find(
      (change) => change.appId === "doubao",
    );
    expect(disappeared).toMatchObject({
      bytes: 0,
      previousBytes: 400,
      delta: -400,
      series: [400, 0],
    });
    expect(summary.totalDelta).toBe(-300);
    expect(summary.totalDeltaRatio).toBeCloseTo(-0.3);
  });

  it("has no delta when only one scan is recorded", () => {
    const summary = buildTrendSummary([entry("s1", 1200, [["codex", 1200]])]);

    expect(summary.previous).toBeNull();
    expect(summary.totalDelta).toBeNull();
    expect(summary.totalDeltaRatio).toBeNull();
    expect(summary.appChanges[0]).toMatchObject({
      appId: "codex",
      bytes: 1200,
      previousBytes: null,
      delta: null,
      series: [1200],
    });
  });

  it("keeps only the latest entries when more than the limit are provided", () => {
    const entries = Array.from({ length: 15 }, (_, index) =>
      entry(`s${index}`, 100 + index, [["codex", 100 + index]]),
    );

    const summary = buildTrendSummary(entries);

    expect(summary.recent).toHaveLength(TREND_RECENT_LIMIT);
    expect(summary.recent[0].id).toBe("s3");
    expect(summary.latest?.id).toBe("s14");
    expect(summary.previous?.id).toBe("s13");
    expect(summary.maxTotalBytes).toBe(114);
  });

  it("reports a null ratio when the previous total is zero", () => {
    const summary = buildTrendSummary([
      entry("s1", 0, []),
      entry("s2", 512, [["codex", 512]]),
    ]);

    expect(summary.totalDelta).toBe(512);
    expect(summary.totalDeltaRatio).toBeNull();
    expect(summary.appChanges[0]).toMatchObject({
      appId: "codex",
      previousBytes: 0,
      delta: 512,
    });
  });
});

describe("format helpers", () => {
  it("formats signed byte deltas", () => {
    expect(formatSignedBytes(0)).toBe("0 B");
    expect(formatSignedBytes(1024)).toBe("+1.00 KB");
    expect(formatSignedBytes(-2048)).toBe("-2.00 KB");
    expect(formatSignedBytes(Number.NaN)).toBe("0 B");
  });

  it("formats delta ratios", () => {
    expect(formatDeltaRatio(null)).toBe("0%");
    expect(formatDeltaRatio(0)).toBe("0%");
    expect(formatDeltaRatio(0.0004)).toBe("+<0.1%");
    expect(formatDeltaRatio(-0.0004)).toBe("-<0.1%");
    expect(formatDeltaRatio(0.125)).toBe("+12.5%");
    expect(formatDeltaRatio(-0.125)).toBe("-12.5%");
    expect(formatDeltaRatio(0.1256)).toBe("+12.6%");
    expect(formatDeltaRatio(1.256)).toBe("+126%");
    expect(formatDeltaRatio(-1)).toBe("-100%");
  });

  it("formats short local dates", () => {
    expect(formatShortDate(new Date(2026, 11, 23, 9, 0).toISOString())).toBe(
      "12/23",
    );
    expect(formatShortDate("not-a-date")).toBe("");
  });
});

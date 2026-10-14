import { describe, expect, it } from "vitest";
import type {
  RetainedItem,
  ScanApp,
  ScanGroup,
  ScanTreeNode,
} from "@/entities/types";
import { buildRanking, filterRankingRows, formatShare } from "./ranking";

function tree(id: string, allocatedBytes: number): ScanTreeNode {
  return {
    id,
    name: id,
    path: `/data/${id}`,
    kind: "directory",
    allocatedBytes,
    logicalBytes: allocatedBytes,
    fileCount: 1,
    children: [],
  };
}

function group(
  id: string,
  appId: string,
  name: string,
  allocatedBytes: number,
): ScanGroup {
  return {
    id,
    ruleId: id,
    appId,
    name,
    category: "类别回退",
    path: `/data/${id}`,
    logicalBytes: allocatedBytes,
    allocatedBytes,
    fileCount: 2,
    directoryCount: 1,
    symlinkCount: 0,
    risk: "safe",
    defaultSelected: true,
    deleteMode: "trash",
    modifiedAt: null,
    tree: tree(id, allocatedBytes),
  };
}

function retained(
  id: string,
  appId: string,
  name: string,
  allocatedBytes: number,
  purpose = "会话数据",
): RetainedItem {
  return {
    id,
    appId,
    category: "类别回退",
    rootPath: "/data/root",
    name,
    path: `/data/root/${name}`,
    purpose,
    kind: "directory",
    allocatedBytes,
    fileCount: 3,
  };
}

const apps: ScanApp[] = [
  { id: "codex", name: "Codex", iconDataUrl: null, confidence: "curated" },
  { id: "doubao", name: "豆包", iconDataUrl: null, confidence: "curated" },
];

describe("buildRanking", () => {
  it("merges cleanable and retained rows, sorted by allocated bytes", () => {
    const data = buildRanking(
      {
        groups: [
          group("small", "codex", "更新缓存", 4096),
          group("big", "doubao", "Web 资源缓存", 8192),
        ],
        retained: [retained("retained-a", "codex", "sessions", 12288)],
      },
      apps,
    );

    expect(data.rows.map((row) => row.name)).toEqual([
      "sessions",
      "Web 资源缓存",
      "更新缓存",
    ]);
    expect(data.cleanableCount).toBe(2);
    expect(data.retainedCount).toBe(1);
    expect(data.totalBytes).toBe(24576);

    const [first, second, third] = data.rows;
    expect(first.kind).toBe("retained");
    expect(first.focusId).toBe("/data/root/sessions");
    expect(first.subtitle).toBe("Codex · 会话数据");
    expect(first.risk).toBeNull();
    expect(first.share).toBeCloseTo(0.5);
    expect(second.kind).toBe("cleanable");
    expect(second.focusId).toBe("big");
    expect(second.subtitle).toBe("豆包");
    expect(second.risk).toBe("safe");
    expect(third.share).toBeCloseTo(4096 / 24576);
  });

  it("falls back to app category when the app name is unknown", () => {
    const data = buildRanking(
      {
        groups: [group("cache", "unknown-app", "缓存", 100)],
        retained: [],
      },
      apps,
    );

    expect(data.rows[0].subtitle).toBe("类别回退");
  });

  it("handles empty reports and zero total bytes", () => {
    expect(buildRanking({ groups: [], retained: [] }, apps)).toEqual({
      rows: [],
      totalBytes: 0,
      cleanableCount: 0,
      retainedCount: 0,
    });

    const data = buildRanking(
      {
        groups: [],
        retained: [
          {
            ...retained("link", "codex", "link", 0),
            kind: "symlink",
          },
        ],
      },
      apps,
    );
    expect(data.totalBytes).toBe(0);
    expect(data.rows[0].share).toBe(0);
  });

  it("filters rows without changing shares", () => {
    const data = buildRanking(
      {
        groups: [group("cache", "codex", "缓存", 4096)],
        retained: [retained("retained-a", "codex", "sessions", 12288)],
      },
      apps,
    );

    expect(filterRankingRows(data.rows, "all")).toHaveLength(2);
    const cleanable = filterRankingRows(data.rows, "cleanable");
    expect(cleanable).toHaveLength(1);
    expect(cleanable[0].share).toBeCloseTo(0.25);
    expect(filterRankingRows(data.rows, "retained")).toHaveLength(1);
  });
});

describe("formatShare", () => {
  it("formats shares for small and large rows", () => {
    expect(formatShare(0)).toBe("0%");
    expect(formatShare(-0.1)).toBe("0%");
    expect(formatShare(Number.NaN)).toBe("0%");
    expect(formatShare(0.0004)).toBe("<0.1%");
    expect(formatShare(0.123)).toBe("12%");
    expect(formatShare(0.0333)).toBe("3.3%");
    expect(formatShare(1)).toBe("100%");
  });
});

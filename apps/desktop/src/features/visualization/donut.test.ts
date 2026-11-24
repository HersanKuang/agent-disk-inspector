import { describe, expect, it } from "vitest";
import type { ScanApp, ScanGroup, ScanTreeNode } from "@/entities/types";
import { buildDonutArcs, buildDonutSlices, formatShare } from "./donut";

const tree: ScanTreeNode = {
  id: "cache",
  name: "Cache",
  path: "~/cache",
  kind: "directory",
  allocatedBytes: 0,
  logicalBytes: 0,
  fileCount: 0,
  children: [],
};

function app(id: string, name: string): ScanApp {
  return { id, name, iconDataUrl: null, confidence: "curated" };
}

function group(
  id: string,
  category: string,
  allocatedBytes: number,
  appId = category.trim().toLowerCase(),
): ScanGroup {
  return {
    id,
    ruleId: id,
    appId,
    name: id,
    category,
    path: `~/${id}`,
    logicalBytes: allocatedBytes,
    allocatedBytes,
    fileCount: 1,
    directoryCount: 1,
    symlinkCount: 0,
    risk: "safe",
    defaultSelected: true,
    deleteMode: "trash",
    modifiedAt: null,
    tree,
  };
}

describe("buildDonutSlices", () => {
  it("aggregates by Agent app and sorts slices by bytes", () => {
    const apps = [app("codex", "Codex"), app("qoder", "Qoder")];
    const slices = buildDonutSlices(
      [
        group("a", "Codex", 600),
        group("b", "Qoder", 300),
        group("c", "Codex", 400),
        group("d", "Empty", 0),
      ],
      apps,
    );

    expect(slices.map((slice) => slice.label)).toEqual(["Codex", "Qoder"]);
    expect(slices[0].bytes).toBe(1000);
    expect(slices[0].share).toBeCloseTo(1000 / 1300);
    expect(slices[1].bytes).toBe(300);
    expect(slices[0].colorClass).toBe("text-chart-1");
    expect(slices[1].swatchClass).toBe("bg-chart-2");
  });

  it("keeps apps separate even when their category is the same and names them from the app list", () => {
    const apps = [app("app-a", "应用甲"), app("app-b", "应用乙")];
    const slices = buildDonutSlices(
      [
        group("g1", "共享分类", 300, "app-a"),
        group("g2", "共享分类", 200, "app-b"),
        group("g3", "共享分类", 100, "app-a"),
      ],
      apps,
    );

    expect(slices.map((slice) => slice.label)).toEqual(["应用甲", "应用乙"]);
    expect(slices.map((slice) => slice.bytes)).toEqual([400, 200]);
    expect(slices.map((slice) => slice.key)).toEqual(["app-a", "app-b"]);
  });

  it("falls back to the category and returns nothing for empty scans", () => {
    expect(buildDonutSlices([group("a", "", 512)], [])[0].label).toBe("未分类");
    expect(
      buildDonutSlices([group("a", "Codex", 512)], [app("codex", "Codex")])[0]
        .label,
    ).toBe("Codex");
    expect(buildDonutSlices([], [])).toEqual([]);
    expect(
      buildDonutSlices([group("a", "Codex", 0)], [app("codex", "Codex")]),
    ).toEqual([]);
  });

  it("cycles chart colors when there are more apps than colors", () => {
    const groups = Array.from({ length: 9 }, (_, index) =>
      group(`g${index}`, `Tool ${index}`, 100 - index),
    );
    const apps = Array.from({ length: 9 }, (_, index) =>
      app(`tool ${index}`, `Tool ${index}`),
    );
    const slices = buildDonutSlices(groups, apps);

    expect(slices).toHaveLength(9);
    expect(slices[8].colorClass).toBe(slices[0].colorClass);
  });
});

describe("buildDonutArcs", () => {
  const options = { center: 84, radius: 62, overlap: 0.75 };
  const apps = [
    app("codex", "Codex"),
    app("qoder", "Qoder"),
    app("trae-cn", "Trae"),
  ];

  it("overlaps adjacent arcs so no gaps appear between slices", () => {
    const slices = buildDonutSlices(
      [
        group("a", "Codex", 50),
        group("b", "Qoder", 30),
        group("c", "Trae", 20),
      ],
      apps,
    );
    const arcs = buildDonutArcs(slices, options);
    const overlapAngle = options.overlap / options.radius;

    expect(arcs).toHaveLength(3);
    expect(arcs[0].startAngle).toBe(0);
    for (let index = 1; index < arcs.length; index += 1) {
      const previous = arcs[index - 1];
      const current = arcs[index];
      expect(previous.endAngle).toBeGreaterThan(current.startAngle);
      expect(previous.endAngle - current.startAngle).toBeCloseTo(
        overlapAngle,
        6,
      );
    }
    expect(arcs[arcs.length - 1].endAngle).toBeGreaterThan(Math.PI * 2);
  });

  it("clamps overlap for tiny slices and returns a full ring for one slice", () => {
    const slices = buildDonutSlices(
      [group("a", "Codex", 9999), group("b", "Qoder", 1)],
      apps,
    );
    const arcs = buildDonutArcs(slices, options);
    const tinySweep = arcs[1].endAngle - arcs[1].startAngle;

    expect(tinySweep).toBeCloseTo(slices[1].share * Math.PI * 3, 6);

    const single = buildDonutArcs(
      [buildDonutSlices([group("a", "Codex", 10)], apps)[0]],
      options,
    );
    expect(single).toHaveLength(1);
    expect(single[0].path.match(/ A /g)).toHaveLength(2);
    expect(buildDonutArcs([], options)).toEqual([]);
  });
});

describe("formatShare", () => {
  it("formats tiny, small, and large percentages", () => {
    expect(formatShare(0)).toBe("0%");
    expect(formatShare(0.0005)).toBe("<0.1%");
    expect(formatShare(0.05)).toBe("5.0%");
    expect(formatShare(0.1234)).toBe("12%");
    expect(formatShare(1)).toBe("100%");
  });
});

import { describe, expect, it } from "vitest";
import type { RetainedItem, ScanGroup, ScanTreeNode } from "@/entities/types";
import {
  OTHER_SLACK_NAME,
  buildSpaceMap,
  getSpaceMapChildren,
  getSpaceMapRevealTarget,
  getSpaceMapTrail,
  isSpaceMapDrillable,
} from "./spaceMap";

function treeNode(
  id: string,
  name: string,
  allocatedBytes: number,
  children: ScanTreeNode[] = [],
): ScanTreeNode {
  return {
    id,
    name,
    path: `~/cache/${name}`,
    kind: children.length > 0 ? "directory" : "file",
    allocatedBytes,
    logicalBytes: allocatedBytes,
    fileCount: children.length,
    children,
  };
}

function group(
  id: string,
  tree: ScanTreeNode,
  appId = "codex",
  risk: ScanGroup["risk"] = "safe",
): ScanGroup {
  return {
    id,
    ruleId: id,
    appId,
    name: id,
    category: "Demo",
    path: tree.path,
    logicalBytes: tree.allocatedBytes,
    allocatedBytes: tree.allocatedBytes,
    fileCount: tree.fileCount,
    directoryCount: 1,
    symlinkCount: 0,
    risk,
    defaultSelected: true,
    deleteMode: "trash",
    modifiedAt: null,
    tree,
  };
}

function retained(
  id: string,
  name: string,
  allocatedBytes: number,
): RetainedItem {
  return {
    id,
    appId: "codex",
    category: "Demo",
    rootPath: "~/data",
    name,
    path: `~/data/${name}`,
    purpose: "会话数据",
    kind: "directory",
    allocatedBytes,
    fileCount: 2,
  };
}

describe("buildSpaceMap", () => {
  it("creates cleanable tree nodes and retained blocks as top-level roots", () => {
    const tree = treeNode("cache", "Cache", 1000, [
      treeNode("cache#a", "a.bin", 600),
      treeNode("cache#b", "b.bin", 300),
    ]);
    const data = buildSpaceMap({
      groups: [group("cache", tree)],
      retained: [retained("sessions", "sessions", 2000)],
    });

    expect(data.totalBytes).toBe(3000);
    expect(data.roots.map((node) => node.name)).toEqual(["sessions", "Cache"]);
    expect(data.roots[0]).toMatchObject({
      key: "retained:sessions",
      kind: "retained",
      risk: null,
      focus: { kind: "retained", id: "~/data/sessions" },
      bytes: 2000,
    });

    const cache = data.roots[1];
    expect(cache.key).toBe("target:cache");
    expect(cache.kind).toBe("cleanable");
    expect(cache.risk).toBe("safe");
    expect(cache.focus).toEqual({ kind: "target", id: "cache" });
    expect(cache.children.map((child) => child.name)).toEqual([
      "a.bin",
      "b.bin",
      OTHER_SLACK_NAME,
    ]);
    expect(cache.children[0]).toMatchObject({
      key: "target:cache/cache#a",
      kind: "cleanable",
      focus: { kind: "target", id: "cache#a" },
    });
    expect(cache.children[2]).toMatchObject({
      name: OTHER_SLACK_NAME,
      kind: "other",
      focus: null,
      bytes: 100,
    });
  });

  it("does not add a slack block when children cover the whole directory", () => {
    const tree = treeNode("cache", "Cache", 1000, [
      treeNode("cache#a", "a.bin", 600),
      treeNode("cache#b", "b.bin", 400),
    ]);
    const data = buildSpaceMap({
      groups: [group("cache", tree)],
      retained: [],
    });

    expect(data.roots[0].children.map((child) => child.name)).toEqual([
      "a.bin",
      "b.bin",
    ]);
    expect(data.roots[0].children.some((child) => child.kind === "other")).toBe(
      false,
    );
  });

  it("inherits risk for cleanable descendants and sorts children by bytes", () => {
    const tree = treeNode("cache", "Cache", 500, [
      treeNode("small", "small.bin", 100),
      treeNode("large", "large.bin", 400),
    ]);
    const data = buildSpaceMap({
      groups: [group("cache", tree, "doubao", "review")],
      retained: [],
    });

    expect(data.roots[0].risk).toBe("review");
    expect(data.roots[0].children.map((child) => child.name)).toEqual([
      "large.bin",
      "small.bin",
    ]);
    expect(
      data.roots[0].children.every((child) => child.risk === "review"),
    ).toBe(true);
  });

  it("maps cleanable and retained blocks to reveal targets while skipping slack blocks", () => {
    const data = buildSpaceMap({
      groups: [
        group(
          "cache",
          treeNode("cache", "Cache", 1000, [treeNode("cache#a", "a.bin", 600)]),
        ),
      ],
      retained: [retained("sessions", "sessions", 2000)],
    });

    expect(
      Array.from(data.byKey.values()).map((node) => [
        node.key,
        getSpaceMapRevealTarget(node),
      ]),
    ).toEqual([
      ["target:cache", { kind: "target", id: "cache" }],
      ["target:cache/cache#a", { kind: "target", id: "cache#a" }],
      ["target:cache/~other", null],
      ["retained:sessions", { kind: "retained", id: "~/data/sessions" }],
    ]);
  });

  it("keeps zero-byte retained items in data but not as drillable children", () => {
    const data = buildSpaceMap({
      groups: [],
      retained: [
        {
          ...retained("link", "link", 0),
          kind: "symlink",
        },
      ],
    });

    expect(data.totalBytes).toBe(0);
    expect(data.roots).toHaveLength(1);
    expect(isSpaceMapDrillable(data.roots[0])).toBe(false);
  });
});

describe("space map navigation helpers", () => {
  const data = buildSpaceMap({
    groups: [
      group(
        "cache",
        treeNode("cache", "Cache", 1000, [
          treeNode("nested", "nested", 1000, [
            treeNode("file", "file.bin", 1000),
          ]),
        ]),
      ),
    ],
    retained: [],
  });

  it("walks children along the zoom path", () => {
    expect(getSpaceMapChildren(data, []).map((node) => node.name)).toEqual([
      "Cache",
    ]);
    expect(
      getSpaceMapChildren(data, ["target:cache"]).map((node) => node.name),
    ).toEqual(["nested"]);
    expect(
      getSpaceMapChildren(data, ["target:cache", "target:cache/nested"]).map(
        (node) => node.name,
      ),
    ).toEqual(["file.bin"]);
    expect(
      getSpaceMapChildren(data, [
        "target:cache",
        "target:cache/nested",
        "target:cache/nested/file",
      ]),
    ).toEqual([]);
    expect(getSpaceMapChildren(data, ["missing"])).toEqual([]);
  });

  it("builds breadcrumb trail and ignores unknown keys", () => {
    expect(
      getSpaceMapTrail(data, [
        "target:cache",
        "target:cache/nested",
        "missing",
      ]).map((node) => node.name),
    ).toEqual(["Cache", "nested"]);
  });

  it("reports drillable nodes only when they have positive children", () => {
    const cache = data.roots[0];
    expect(isSpaceMapDrillable(cache)).toBe(true);
    expect(isSpaceMapDrillable(cache.children[0])).toBe(true);
    expect(isSpaceMapDrillable(cache.children[0].children[0])).toBe(false);
  });
});

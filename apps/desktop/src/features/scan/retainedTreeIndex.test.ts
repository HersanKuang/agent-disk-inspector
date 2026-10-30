import { describe, expect, it } from "vitest";
import type { RetainedItem } from "@/entities/types";
import {
  buildRetainedTree,
  collectRetainedPurposes,
  collectRetainedUsage,
  countRetainedLeaves,
  retainedAncestorIds,
  visibleRetainedRows,
} from "./retainedTreeIndex";

function makeItem(overrides: Partial<RetainedItem>): RetainedItem {
  return {
    id: "demo:sessions",
    appId: "demo",
    category: "Demo",
    rootPath: "~/demo",
    name: "sessions",
    path: "~/demo/sessions",
    purpose: "会话数据",
    kind: "directory",
    allocatedBytes: 0,
    fileCount: 0,
    ...overrides,
  };
}

const items: RetainedItem[] = [
  makeItem({
    name: "Default",
    path: "~/demo/Default",
    purpose: "Chromium 配置与缓存容器",
    allocatedBytes: 1000,
    fileCount: 3,
  }),
  makeItem({
    name: "Cookies",
    path: "~/demo/Default/Cookies",
    purpose: "登录凭据与密钥",
    allocatedBytes: 200,
    fileCount: 1,
  }),
  makeItem({
    allocatedBytes: 500,
    fileCount: 2,
  }),
  makeItem({
    appId: "other",
    category: "Other",
    rootPath: "~/Library/Application Support/Other",
    name: "config.toml",
    path: "~/Library/Application Support/Other/config.toml",
    purpose: "用户配置",
    kind: "file",
    allocatedBytes: 50,
    fileCount: 1,
  }),
  makeItem({
    name: "state.db",
    path: "~/demo/runtime/state.db",
    purpose: "SQLite 数据库",
    kind: "file",
    allocatedBytes: 300,
    fileCount: 1,
  }),
];

describe("buildRetainedTree", () => {
  const roots = buildRetainedTree(items);

  it("groups retained items under their app data roots sorted by usage descending", () => {
    expect(roots.map((root) => root.path)).toEqual([
      "~/demo",
      "~/Library/Application Support/Other",
    ]);
    expect(roots[0].name).toBe("~/demo");
    expect(roots[0].category).toBe("Demo");
    expect(roots[0].itemCount).toBe(4);
    expect(roots[1].children.map((child) => child.name)).toEqual([
      "config.toml",
    ]);
    expect(roots[1].children[0].kind).toBe("file");
    expect(roots[1].children[0].item?.purpose).toBe("用户配置");
  });

  it("builds nested directories and keeps retained items on their directory nodes", () => {
    const defaultNode = roots[0].children.find(
      (child) => child.name === "Default",
    );
    expect(defaultNode?.item?.purpose).toBe("Chromium 配置与缓存容器");
    expect(defaultNode?.itemCount).toBe(2);
    expect(defaultNode?.children.map((child) => child.name)).toEqual([
      "Cookies",
    ]);
    expect(defaultNode?.children[0].item?.purpose).toBe("登录凭据与密钥");
  });

  it("creates intermediate directory nodes for deeper retained files", () => {
    const runtime = roots[0].children.find((child) => child.name === "runtime");
    expect(runtime?.item).toBeNull();
    expect(runtime?.kind).toBe("directory");
    expect(runtime?.itemCount).toBe(1);
    expect(runtime?.children[0].path).toBe("~/demo/runtime/state.db");
  });

  it("sorts roots and siblings by aggregated usage descending", () => {
    const sorted = buildRetainedTree([
      makeItem({
        id: "demo:small",
        name: "small",
        path: "~/demo/small",
        allocatedBytes: 100,
        fileCount: 1,
      }),
      makeItem({
        id: "demo:large",
        name: "large",
        path: "~/demo/large",
        allocatedBytes: 600,
        fileCount: 2,
      }),
      makeItem({
        id: "other:tiny",
        appId: "other",
        rootPath: "~/Library/Application Support/Other",
        name: "tiny",
        path: "~/Library/Application Support/Other/tiny",
        allocatedBytes: 50,
        fileCount: 1,
      }),
    ]);

    expect(sorted.map((root) => root.path)).toEqual([
      "~/demo",
      "~/Library/Application Support/Other",
    ]);
    expect(sorted[0].children.map((child) => child.name)).toEqual([
      "large",
      "small",
    ]);
  });
});

describe("countRetainedLeaves", () => {
  it("counts only leaf retained rows and ignores directories with children", () => {
    const roots = buildRetainedTree(items);

    expect(countRetainedLeaves(roots)).toBe(4);
  });

  it("counts an empty directory node as one leaf", () => {
    const roots = buildRetainedTree([
      makeItem({ name: "empty", path: "~/demo/empty" }),
    ]);

    expect(countRetainedLeaves(roots)).toBe(1);
  });
});

describe("visibleRetainedRows", () => {
  const roots = buildRetainedTree(items);

  it("shows only collapsed roots by default", () => {
    expect(
      visibleRetainedRows(roots, new Set()).map((row) => row.node.path),
    ).toEqual(["~/demo", "~/Library/Application Support/Other"]);
  });

  it("expands one level without revealing collapsed nested directories", () => {
    const rows = visibleRetainedRows(roots, new Set(["~/demo"]));

    expect(rows.map((row) => [row.node.path, row.depth])).toEqual([
      ["~/demo", 0],
      ["~/demo/Default", 1],
      ["~/demo/sessions", 1],
      ["~/demo/runtime", 1],
      ["~/Library/Application Support/Other", 0],
    ]);
  });

  it("reveals nested retained items when their directory is expanded", () => {
    const rows = visibleRetainedRows(
      roots,
      new Set(["~/demo", "~/demo/Default"]),
    );

    expect(rows.map((row) => [row.node.path, row.depth])).toEqual([
      ["~/demo", 0],
      ["~/demo/Default", 1],
      ["~/demo/Default/Cookies", 2],
      ["~/demo/sessions", 1],
      ["~/demo/runtime", 1],
      ["~/Library/Application Support/Other", 0],
    ]);
  });

  it("ignores expanded ids whose parent is still collapsed", () => {
    const rows = visibleRetainedRows(roots, new Set(["~/demo/Default"]));

    expect(rows.map((row) => row.node.path)).toEqual([
      "~/demo",
      "~/Library/Application Support/Other",
    ]);
  });
});

describe("retainedAncestorIds", () => {
  const roots = buildRetainedTree(items);

  it("returns ancestors from root to parent for nested nodes", () => {
    expect(retainedAncestorIds(roots, "~/demo/Default/Cookies")).toEqual([
      "~/demo",
      "~/demo/Default",
    ]);
    expect(retainedAncestorIds(roots, "~/demo/sessions")).toEqual(["~/demo"]);
  });

  it("returns an empty list for roots and null for unknown paths", () => {
    expect(retainedAncestorIds(roots, "~/demo")).toEqual([]);
    expect(retainedAncestorIds(roots, "~/demo/missing")).toBeNull();
  });
});

describe("collectRetainedPurposes", () => {
  const roots = buildRetainedTree(items);
  const purposes = collectRetainedPurposes(roots);

  it("uses the item's own purpose for retained item rows", () => {
    expect(purposes.get("~/demo/Default")).toEqual({
      primary: "Chromium 配置与缓存容器",
      all: ["Chromium 配置与缓存容器"],
    });
    expect(purposes.get("~/demo/Default/Cookies")).toEqual({
      primary: "登录凭据与密钥",
      all: ["登录凭据与密钥"],
    });
    expect(purposes.get("~/demo/sessions")).toEqual({
      primary: "会话数据",
      all: ["会话数据"],
    });
  });

  it("aggregates distinct descendant purposes for grouping rows", () => {
    expect(purposes.get("~/demo/runtime")).toEqual({
      primary: "SQLite 数据库",
      all: ["SQLite 数据库"],
    });
    expect(purposes.get("~/demo")).toEqual({
      primary: "Chromium 配置与缓存容器",
      all: [
        "Chromium 配置与缓存容器",
        "登录凭据与密钥",
        "会话数据",
        "SQLite 数据库",
      ],
    });
    expect(purposes.get("~/Library/Application Support/Other")).toEqual({
      primary: "用户配置",
      all: ["用户配置"],
    });
  });
});

describe("collectRetainedUsage", () => {
  const roots = buildRetainedTree(items);
  const usages = collectRetainedUsage(roots);

  it("uses each retained item's own stats and aggregates non-item grouping rows", () => {
    expect(usages.get("~/demo")).toEqual({
      allocatedBytes: 1800,
      fileCount: 6,
      measured: true,
    });
    expect(usages.get("~/demo/Default")).toEqual({
      allocatedBytes: 1000,
      fileCount: 3,
      measured: true,
    });
    expect(usages.get("~/demo/Default/Cookies")).toEqual({
      allocatedBytes: 200,
      fileCount: 1,
      measured: true,
    });
    expect(usages.get("~/demo/runtime")).toEqual({
      allocatedBytes: 300,
      fileCount: 1,
      measured: true,
    });
    expect(usages.get("~/Library/Application Support/Other")).toEqual({
      allocatedBytes: 50,
      fileCount: 1,
      measured: true,
    });
  });

  it("marks symlink-only branches as unmeasured without following them", () => {
    const linkTree = buildRetainedTree([
      makeItem({
        id: "demo:link",
        name: "link",
        path: "~/demo/link",
        kind: "symlink",
      }),
    ]);

    const linkUsages = collectRetainedUsage(linkTree);

    expect(linkUsages.get("~/demo/link")).toEqual({
      allocatedBytes: 0,
      fileCount: 0,
      measured: false,
    });
    expect(linkUsages.get("~/demo")).toEqual({
      allocatedBytes: 0,
      fileCount: 0,
      measured: false,
    });
  });
});

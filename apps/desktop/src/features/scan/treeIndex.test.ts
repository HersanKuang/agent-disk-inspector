import { describe, expect, it } from "vitest";
import type { ScanGroup, ScanTreeNode } from "@/entities/types";
import {
  ancestorIds,
  buildTreeIndex,
  countLeafRows,
  defaultCollapsedIds,
  deriveSelection,
  subtreeIds,
  toggleAll,
  toggleSubtree,
  visibleRows,
} from "./treeIndex";

const fileA: ScanTreeNode = {
  id: "cache#2",
  name: "a.bin",
  path: "~/cache/nested/a.bin",
  kind: "file",
  allocatedBytes: 200,
  logicalBytes: 190,
  fileCount: 1,
  children: [],
};

const fileB: ScanTreeNode = {
  id: "cache#3",
  name: "b.bin",
  path: "~/cache/nested/b.bin",
  kind: "file",
  allocatedBytes: 400,
  logicalBytes: 390,
  fileCount: 1,
  children: [],
};

const nested: ScanTreeNode = {
  id: "cache#1",
  name: "nested",
  path: "~/cache/nested",
  kind: "directory",
  allocatedBytes: 600,
  logicalBytes: 580,
  fileCount: 2,
  children: [fileA, fileB],
};

const topFile: ScanTreeNode = {
  id: "cache#4",
  name: "top.bin",
  path: "~/cache/top.bin",
  kind: "file",
  allocatedBytes: 400,
  logicalBytes: 380,
  fileCount: 1,
  children: [],
};

const root: ScanTreeNode = {
  id: "cache",
  name: "Cache",
  path: "~/cache",
  kind: "directory",
  allocatedBytes: 1000,
  logicalBytes: 960,
  fileCount: 3,
  children: [nested, topFile],
};

function makeGroup(overrides: Partial<ScanGroup> = {}): ScanGroup {
  return {
    id: "cache",
    ruleId: "cache",
    appId: "demo",
    name: "Cache",
    category: "Demo",
    path: "~/cache",
    logicalBytes: 960,
    allocatedBytes: 1000,
    fileCount: 3,
    directoryCount: 2,
    symlinkCount: 0,
    risk: "safe",
    defaultSelected: true,
    deleteMode: "trash",
    modifiedAt: null,
    tree: root,
    ...overrides,
  };
}

describe("buildTreeIndex", () => {
  it("flattens every directory and file with depth and parent links", () => {
    const group = makeGroup();
    const index = buildTreeIndex([group]);

    expect(index.rows.map((row) => row.id)).toEqual([
      "cache",
      "cache#1",
      "cache#3",
      "cache#2",
      "cache#4",
    ]);
    expect(index.rows.map((row) => row.depth)).toEqual([0, 1, 2, 2, 1]);
    expect(index.byId.get("cache")?.childIds).toEqual(["cache#1", "cache#4"]);
    expect(index.byId.get("cache#1")?.childIds).toEqual(["cache#3", "cache#2"]);
    expect(index.byId.get("cache#2")?.parentId).toBe("cache#1");
    expect(index.selectableRootIds).toEqual(["cache"]);
    expect(index.selectableIds).toHaveLength(5);
  });

  it("sorts roots and every nesting level by allocated bytes descending", () => {
    const smallGroup = makeGroup({
      id: "small",
      ruleId: "small",
      tree: {
        ...topFile,
        id: "small",
        allocatedBytes: 100,
        children: [],
      },
    });
    const largeGroup = makeGroup({
      id: "large",
      ruleId: "large",
      tree: {
        ...root,
        id: "large",
        allocatedBytes: 2000,
        children: [
          { ...fileA, id: "large#a", allocatedBytes: 100 },
          { ...fileB, id: "large#b", allocatedBytes: 900 },
        ],
      },
    });
    const index = buildTreeIndex([smallGroup, largeGroup]);

    expect(index.rootIds).toEqual(["large", "small"]);
    expect(index.byId.get("large")?.childIds).toEqual(["large#b", "large#a"]);
    expect(visibleRows(index, new Set()).map((row) => row.id)).toEqual([
      "large",
      "large#b",
      "large#a",
      "small",
    ]);
  });

  it("marks protected groups and permanent delete rules as unselectable", () => {
    const protectedGroup = makeGroup({
      id: "protected",
      ruleId: "protected",
      risk: "protected",
      tree: { ...root, id: "protected" },
    });
    const permanentGroup = makeGroup({
      id: "permanent",
      ruleId: "permanent",
      deleteMode: "permanent",
      tree: { ...root, id: "permanent" },
    });
    const index = buildTreeIndex([protectedGroup, permanentGroup]);

    expect(index.selectableRootIds).toEqual([]);
    expect(index.selectableIds).toEqual([]);
    expect(toggleSubtree(index, new Set(), "protected", true).size).toBe(0);
    expect(toggleAll(index, new Set(), true).size).toBe(0);
  });
});

describe("countLeafRows", () => {
  it("counts only leaf rows and ignores directories with children", () => {
    const index = buildTreeIndex([makeGroup()]);

    expect(countLeafRows(index)).toBe(3);
  });

  it("counts an empty directory row as one leaf", () => {
    const index = buildTreeIndex([
      makeGroup({
        tree: {
          ...root,
          children: [
            {
              id: "cache#empty",
              name: "empty",
              path: "~/cache/empty",
              kind: "directory",
              allocatedBytes: 0,
              logicalBytes: 0,
              fileCount: 0,
              children: [],
            },
          ],
        },
      }),
    ]);

    expect(countLeafRows(index)).toBe(1);
  });
});

describe("defaultCollapsedIds", () => {
  it("collapses top-level folders that have children", () => {
    const index = buildTreeIndex([makeGroup()]);

    expect([...defaultCollapsedIds(index)]).toEqual(["cache"]);
    expect(
      visibleRows(index, defaultCollapsedIds(index)).map((row) => row.id),
    ).toEqual(["cache"]);
  });

  it("skips top-level entries without children", () => {
    const singleFile = makeGroup({
      id: "solo",
      ruleId: "solo",
      tree: { ...topFile, id: "solo" },
    });
    const index = buildTreeIndex([singleFile]);

    expect(defaultCollapsedIds(index).size).toBe(0);
    expect(visibleRows(index, defaultCollapsedIds(index))).toHaveLength(1);
  });
});

describe("visibleRows", () => {
  const index = buildTreeIndex([makeGroup()]);

  it("lists the full tree when nothing is collapsed", () => {
    expect(visibleRows(index, new Set()).map((row) => row.id)).toEqual([
      "cache",
      "cache#1",
      "cache#3",
      "cache#2",
      "cache#4",
    ]);
  });

  it("hides all descendants of a collapsed folder", () => {
    const rows = visibleRows(index, new Set(["cache#1"]));

    expect(rows.map((row) => row.id)).toEqual(["cache", "cache#1", "cache#4"]);
  });

  it("hides the entire subtree when a root folder is collapsed", () => {
    const rows = visibleRows(index, new Set(["cache"]));

    expect(rows.map((row) => row.id)).toEqual(["cache"]);
  });

  it("ignores leaves marked as collapsed", () => {
    const rows = visibleRows(index, new Set(["cache#2", "cache#4"]));

    expect(rows.map((row) => row.id)).toEqual([
      "cache",
      "cache#1",
      "cache#3",
      "cache#2",
      "cache#4",
    ]);
  });
});

describe("selection derivation", () => {
  const index = buildTreeIndex([makeGroup()]);

  it("starts with no targets", () => {
    const derived = deriveSelection(index, new Set());

    expect(derived.targetIds).toEqual([]);
    expect(derived.targetBytes).toBe(0);
    expect(derived.selectedCount).toBe(0);
    expect(derived.allSelected).toBe(false);
    expect(derived.someSelected).toBe(false);
    expect(derived.states.get("cache")).toBe("none");
  });

  it("selects a whole directory and collapses it into one cleanup target", () => {
    const selected = toggleSubtree(index, new Set(), "cache#1", true);
    const derived = deriveSelection(index, selected);

    expect(subtreeIds(index, "cache#1")).toEqual([
      "cache#1",
      "cache#2",
      "cache#3",
    ]);
    expect(derived.states.get("cache#1")).toBe("all");
    expect(derived.states.get("cache")).toBe("some");
    expect(derived.targetIds).toEqual(["cache#1"]);
    expect(derived.targetBytes).toBe(600);
    expect(derived.selectedCount).toBe(2);
    expect(derived.allSelected).toBe(false);
    expect(derived.someSelected).toBe(true);
  });

  it("selects a single file without selecting its ancestors", () => {
    const selected = toggleSubtree(index, new Set(), "cache#2", true);
    const derived = deriveSelection(index, selected);

    expect(derived.states.get("cache#2")).toBe("all");
    expect(derived.states.get("cache#1")).toBe("some");
    expect(derived.states.get("cache")).toBe("some");
    expect(derived.targetIds).toEqual(["cache#2"]);
    expect(derived.targetBytes).toBe(200);
    expect(derived.selectedCount).toBe(1);
  });

  it("collapses fully selected children into their parent directory", () => {
    let selected = toggleSubtree(index, new Set(), "cache#2", true);
    selected = toggleSubtree(index, selected, "cache#3", true);
    const derived = deriveSelection(index, selected);

    expect(derived.states.get("cache#1")).toBe("all");
    expect(derived.targetIds).toEqual(["cache#1"]);
    expect(derived.targetBytes).toBe(600);
    expect(derived.selectedCount).toBe(2);
  });

  it("does not count an auto-checked parent directory in the selected total", () => {
    const singleChildIndex = buildTreeIndex([
      makeGroup({
        id: "solo",
        ruleId: "solo",
        tree: {
          ...root,
          id: "solo",
          children: [
            {
              ...nested,
              id: "solo#1",
              children: [{ ...fileA, id: "solo#2" }],
            },
          ],
        },
      }),
    ]);
    const selected = toggleSubtree(singleChildIndex, new Set(), "solo#2", true);
    const derived = deriveSelection(singleChildIndex, selected);

    expect(derived.states.get("solo#1")).toBe("all");
    expect(derived.states.get("solo")).toBe("all");
    expect(derived.selectedCount).toBe(1);
  });

  it("selects all nodes and reports the root as the target", () => {
    const selected = toggleAll(index, new Set(), true);
    const derived = deriveSelection(index, selected);

    expect(selected.size).toBe(5);
    expect(derived.states.get("cache")).toBe("all");
    expect(derived.targetIds).toEqual(["cache"]);
    expect(derived.targetBytes).toBe(1000);
    expect(derived.selectedCount).toBe(3);
    expect(derived.allSelected).toBe(true);
    expect(derived.someSelected).toBe(true);
  });

  it("changes the selected total by one when toggling a single file after select all", () => {
    let selected = toggleAll(index, new Set(), true);
    expect(deriveSelection(index, selected).selectedCount).toBe(3);

    selected = toggleSubtree(index, selected, "cache#2", false);
    const afterUncheck = deriveSelection(index, selected);
    expect(afterUncheck.states.get("cache#2")).toBe("none");
    expect(afterUncheck.states.get("cache#1")).toBe("some");
    expect(afterUncheck.selectedCount).toBe(2);

    selected = toggleSubtree(index, selected, "cache#2", true);
    const afterRecheck = deriveSelection(index, selected);
    expect(afterRecheck.states.get("cache#1")).toBe("all");
    expect(afterRecheck.states.get("cache")).toBe("all");
    expect(afterRecheck.selectedCount).toBe(3);
  });

  it("clears parent states after unchecking every child", () => {
    let selected = toggleSubtree(index, new Set(), "cache#1", true);
    expect(deriveSelection(index, selected).selectedCount).toBe(2);

    selected = toggleSubtree(index, selected, "cache#2", false);
    selected = toggleSubtree(index, selected, "cache#3", false);
    const derived = deriveSelection(index, selected);

    expect(derived.states.get("cache#1")).toBe("none");
    expect(derived.states.get("cache")).toBe("none");
    expect(derived.selectedCount).toBe(0);
    expect(derived.targetIds).toEqual([]);
    expect(derived.someSelected).toBe(false);
  });

  it("keeps remaining selections as separate targets after unchecking a node", () => {
    let selected = toggleAll(index, new Set(), true);
    selected = toggleSubtree(index, selected, "cache#3", false);
    const derived = deriveSelection(index, selected);

    expect(derived.states.get("cache")).toBe("some");
    expect(derived.states.get("cache#1")).toBe("some");
    expect(derived.targetIds).toEqual(["cache#2", "cache#4"]);
    expect(derived.targetBytes).toBe(600);
    expect(derived.selectedCount).toBe(2);
    expect(derived.allSelected).toBe(false);
  });

  it("lists symlinks as unselectable without blocking parent selection", () => {
    const symlink: ScanTreeNode = {
      id: "cache#5",
      name: "link.bin",
      path: "~/cache/link.bin",
      kind: "symlink",
      allocatedBytes: 0,
      logicalBytes: 0,
      fileCount: 0,
      children: [],
    };
    const symlinkIndex = buildTreeIndex([
      makeGroup({
        tree: { ...root, children: [...root.children, symlink] },
      }),
    ]);

    expect(symlinkIndex.byId.get("cache#5")?.selectable).toBe(false);
    const selected = toggleAll(symlinkIndex, new Set(), true);
    expect(selected.has("cache#5")).toBe(false);
    expect(
      toggleSubtree(symlinkIndex, selected, "cache#5", true).has("cache#5"),
    ).toBe(false);
    const derived = deriveSelection(symlinkIndex, selected);
    expect(derived.states.get("cache#5")).toBe("none");
    expect(derived.states.get("cache")).toBe("all");
    expect(derived.targetIds).toEqual(["cache"]);
    expect(derived.selectedCount).toBe(3);
  });

  it("returns ancestor ids from parent up to the root", () => {
    expect(ancestorIds(index, "cache#2")).toEqual(["cache#1", "cache"]);
    expect(ancestorIds(index, "cache#1")).toEqual(["cache"]);
    expect(ancestorIds(index, "cache")).toEqual([]);
    expect(ancestorIds(index, "missing")).toEqual([]);
  });
});

import { describe, expect, it } from "vitest";
import type { RetainedItem } from "@/entities/types";
import { buildRetainedTree } from "./retainedTreeIndex";
import {
  canToggleRetainedNode,
  deriveRetainedSelection,
  isRetainedSelectable,
  toggleAllRetainedNodes,
  toggleRetainedNode,
} from "./retainedSelection";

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
    id: "demo:Default",
    name: "Default",
    path: "~/demo/Default",
    allocatedBytes: 10000,
    fileCount: 10,
  }),
  makeItem({
    id: "demo:Default/Cookies",
    name: "Cookies",
    path: "~/demo/Default/Cookies",
    purpose: "登录凭据与密钥",
    allocatedBytes: 2000,
    fileCount: 2,
  }),
  makeItem({
    id: "demo:Default/Local Storage",
    name: "Local Storage",
    path: "~/demo/Default/Local Storage",
    purpose: "用户数据与本地存储",
    allocatedBytes: 3000,
    fileCount: 3,
  }),
  makeItem({
    id: "demo:Single",
    name: "Single",
    path: "~/demo/Single",
    allocatedBytes: 4000,
    fileCount: 4,
  }),
  makeItem({
    id: "demo:Single/Only",
    name: "Only",
    path: "~/demo/Single/Only",
    allocatedBytes: 4000,
    fileCount: 4,
  }),
  makeItem({
    id: "demo:sessions",
    allocatedBytes: 5000,
    fileCount: 5,
  }),
  makeItem({
    id: "demo:runtime/state.db",
    name: "state.db",
    path: "~/demo/runtime/state.db",
    purpose: "SQLite 数据库",
    kind: "file",
    allocatedBytes: 1000,
    fileCount: 1,
  }),
  makeItem({
    id: "demo:link",
    name: "link",
    path: "~/demo/link",
    kind: "symlink",
  }),
];

describe("retained selection", () => {
  const roots = buildRetainedTree(items);

  it("marks only retained items with cleanable kinds as selectable", () => {
    const root = roots[0];
    const runtime = root.children.find((child) => child.name === "runtime");
    const link = root.children.find((child) => child.name === "link");
    const sessions = root.children.find((child) => child.name === "sessions");

    expect(runtime?.item).toBeNull();
    expect(runtime && isRetainedSelectable(runtime)).toBe(false);
    expect(link && isRetainedSelectable(link)).toBe(false);
    expect(sessions && isRetainedSelectable(sessions)).toBe(true);
  });

  it("cascades selection from a container item to selectable descendants", () => {
    const selected = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/Default",
      true,
    );
    const derived = deriveRetainedSelection(roots, selected);

    expect(derived.states.get("~/demo/Default")).toBe("all");
    expect(derived.states.get("~/demo/Default/Cookies")).toBe("all");
    expect(derived.targetIds).toEqual(["demo:Default"]);
    expect(derived.targetBytes).toBe(10000);
    expect(derived.selectedCount).toBe(2);
  });

  it("keeps a container parent unselected when only its child is toggled", () => {
    const selected = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/Single/Only",
      true,
    );
    const derived = deriveRetainedSelection(roots, selected);

    expect(derived.states.get("~/demo/Single")).toBe("some");
    expect(derived.states.get("~/demo/Single/Only")).toBe("all");
    expect(derived.targetIds).toEqual(["demo:Single/Only"]);
    expect(derived.targetBytes).toBe(4000);
    expect(derived.selectedCount).toBe(1);
  });

  it("removes a selected parent when one of its children is unchecked", () => {
    const parentChecked = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/Default",
      true,
    );
    const childUnchecked = toggleRetainedNode(
      roots,
      parentChecked,
      "~/demo/Default/Cookies",
      false,
    );
    const derived = deriveRetainedSelection(roots, childUnchecked);

    expect(derived.states.get("~/demo/Default")).toBe("some");
    expect(derived.states.get("~/demo/Default/Cookies")).toBe("none");
    expect(derived.targetIds).toEqual(["demo:Default/Local Storage"]);
    expect(derived.selectedCount).toBe(1);
  });

  it("clears descendants when unchecking a parent item", () => {
    const checked = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/Default",
      true,
    );
    const unchecked = toggleRetainedNode(
      roots,
      checked,
      "~/demo/Default",
      false,
    );
    const derived = deriveRetainedSelection(roots, unchecked);

    expect(derived.states.get("~/demo/Default")).toBe("none");
    expect(derived.states.get("~/demo/Default/Cookies")).toBe("none");
    expect(derived.targetIds).toEqual([]);
    expect(derived.selectedCount).toBe(0);
  });

  it("ignores toggles for intermediate and symlink rows", () => {
    const unchanged = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/runtime",
      true,
    );
    const symlink = toggleRetainedNode(roots, unchanged, "~/demo/link", true);

    expect(symlink.size).toBe(0);
  });

  it("allows toggling a top-level data root for cascading selection", () => {
    const root = roots[0];

    expect(canToggleRetainedNode(root, true)).toBe(true);
    expect(canToggleRetainedNode(root, false)).toBe(false);

    const selected = toggleRetainedNode(roots, new Set(), "~/demo", true);
    const derived = deriveRetainedSelection(roots, selected);

    expect(derived.states.get("~/demo")).toBe("all");
    expect(derived.allSelected).toBe(true);
    expect(derived.targetIds).toEqual([
      "demo:Default",
      "demo:sessions",
      "demo:Single",
      "demo:runtime/state.db",
    ]);
    expect(derived.targetBytes).toBe(20000);
    expect(derived.selectedCount).toBe(5);

    const cleared = toggleRetainedNode(roots, selected, "~/demo", false);
    const empty = deriveRetainedSelection(roots, cleared);
    expect(empty.states.get("~/demo")).toBe("none");
    expect(empty.targetIds).toEqual([]);
    expect(empty.selectedCount).toBe(0);
  });

  it("shows a top-level data root as partially selected when only one child is checked", () => {
    const selected = toggleRetainedNode(
      roots,
      new Set(),
      "~/demo/sessions",
      true,
    );
    const derived = deriveRetainedSelection(roots, selected);

    expect(derived.states.get("~/demo")).toBe("some");
    expect(derived.targetIds).toEqual(["demo:sessions"]);
    expect(derived.selectedCount).toBe(1);
  });

  it("disables a top-level data root without selectable descendants", () => {
    const symlinkRoots = buildRetainedTree([
      makeItem({
        id: "demo:link",
        name: "link",
        path: "~/demo/link",
        kind: "symlink",
      }),
    ]);

    expect(canToggleRetainedNode(symlinkRoots[0], true)).toBe(false);
    expect(
      toggleRetainedNode(symlinkRoots, new Set(), "~/demo", true).size,
    ).toBe(0);
  });

  it("supports selecting multiple items across branches", () => {
    let selected: Set<string> = new Set();
    selected = toggleRetainedNode(roots, selected, "~/demo/Default", true);
    selected = toggleRetainedNode(roots, selected, "~/demo/sessions", true);
    selected = toggleRetainedNode(
      roots,
      selected,
      "~/demo/runtime/state.db",
      true,
    );
    const derived = deriveRetainedSelection(roots, selected);

    expect(derived.targetIds).toEqual([
      "demo:Default",
      "demo:sessions",
      "demo:runtime/state.db",
    ]);
    expect(derived.targetBytes).toBe(16000);
    expect(derived.selectedCount).toBe(4);
  });

  it("supports select all and clearing all selectable retained items", () => {
    const allSelected = toggleAllRetainedNodes(roots, new Set(), true);
    const derived = deriveRetainedSelection(roots, allSelected);

    expect(derived.allSelected).toBe(true);
    expect(derived.someSelected).toBe(true);
    expect(derived.states.get("~/demo/Default")).toBe("all");
    expect(derived.states.get("~/demo/Single")).toBe("all");
    expect(derived.targetIds).toEqual([
      "demo:Default",
      "demo:sessions",
      "demo:Single",
      "demo:runtime/state.db",
    ]);
    expect(derived.targetBytes).toBe(20000);
    expect(derived.selectedCount).toBe(5);

    const cleared = toggleAllRetainedNodes(roots, allSelected, false);
    const empty = deriveRetainedSelection(roots, cleared);
    expect(empty.allSelected).toBe(false);
    expect(empty.someSelected).toBe(false);
    expect(empty.targetIds).toEqual([]);
    expect(empty.targetBytes).toBe(0);
    expect(empty.selectedCount).toBe(0);
  });
});

import type { RiskLevel, ScanGroup, ScanTreeNode } from "@/entities/types";

export type NodeSelectionState = "none" | "some" | "all";

export interface TreeIndexRow {
  id: string;
  node: ScanTreeNode;
  depth: number;
  ruleId: string;
  groupId: string;
  groupName: string;
  category: string;
  risk: RiskLevel;
  selectable: boolean;
  parentId: string | null;
  childIds: string[];
}

export interface TreeIndex {
  rows: TreeIndexRow[];
  byId: Map<string, TreeIndexRow>;
  rootIds: string[];
  selectableRootIds: string[];
  selectableIds: string[];
}

export interface SelectionDerivation {
  states: Map<string, NodeSelectionState>;
  targetIds: string[];
  targetBytes: number;
  selectedCount: number;
  allSelected: boolean;
  someSelected: boolean;
}

export function buildTreeIndex(groups: ScanGroup[]): TreeIndex {
  const rows: TreeIndexRow[] = [];
  const byId = new Map<string, TreeIndexRow>();
  const rootIds: string[] = [];
  const selectableRootIds: string[] = [];
  const selectableIds: string[] = [];

  const visit = (
    node: ScanTreeNode,
    depth: number,
    group: ScanGroup,
    parentId: string | null,
    selectable: boolean,
  ) => {
    const nodeSelectable = selectable && node.kind !== "symlink";
    const row: TreeIndexRow = {
      id: node.id,
      node,
      depth,
      ruleId: group.ruleId,
      groupId: group.id,
      groupName: group.name,
      category: group.category,
      risk: group.risk,
      selectable: nodeSelectable,
      parentId,
      childIds: [],
    };
    rows.push(row);
    byId.set(row.id, row);
    if (parentId === null) {
      rootIds.push(row.id);
      if (nodeSelectable) selectableRootIds.push(row.id);
    } else {
      byId.get(parentId)?.childIds.push(row.id);
    }
    const children = [...node.children].sort(
      (left, right) => right.allocatedBytes - left.allocatedBytes,
    );
    for (const child of children) {
      visit(child, depth + 1, group, row.id, nodeSelectable);
    }
  };

  const sortedGroups = [...groups].sort(
    (left, right) => right.tree.allocatedBytes - left.tree.allocatedBytes,
  );
  for (const group of sortedGroups) {
    const selectable =
      group.risk !== "protected" && group.deleteMode === "trash";
    visit(group.tree, 0, group, null, selectable);
  }

  for (const row of rows) {
    if (row.selectable) selectableIds.push(row.id);
  }

  return { rows, byId, rootIds, selectableRootIds, selectableIds };
}

/** 统计明细树的末级行数：有子项的目录行不计入，仅无子项的目录或文件计为一个。 */
export function countLeafRows(index: TreeIndex): number {
  return index.rows.reduce(
    (count, row) => count + (row.childIds.length === 0 ? 1 : 0),
    0,
  );
}

export function defaultCollapsedIds(index: TreeIndex): ReadonlySet<string> {
  const ids = new Set<string>();
  for (const rootId of index.rootIds) {
    const row = index.byId.get(rootId);
    if (row && row.childIds.length > 0) ids.add(rootId);
  }
  return ids;
}

export function visibleRows(
  index: TreeIndex,
  collapsedIds: ReadonlySet<string>,
): TreeIndexRow[] {
  const visible: TreeIndexRow[] = [];
  const visit = (id: string) => {
    const row = index.byId.get(id);
    if (!row) return;
    visible.push(row);
    if (row.childIds.length === 0 || collapsedIds.has(id)) return;
    for (const childId of row.childIds) visit(childId);
  };
  for (const rootId of index.rootIds) visit(rootId);
  return visible;
}

export function subtreeIds(index: TreeIndex, nodeId: string): string[] {
  const root = index.byId.get(nodeId);
  if (!root) return [];
  const ids: string[] = [];
  const stack = [nodeId];
  while (stack.length > 0) {
    const id = stack.pop();
    if (id === undefined) break;
    ids.push(id);
    const row = index.byId.get(id);
    if (row) {
      for (const childId of row.childIds) stack.push(childId);
    }
  }
  return ids;
}

/** 返回指定节点的祖先节点 id（从父级到根）；根节点或未知节点返回空列表。 */
export function ancestorIds(index: TreeIndex, nodeId: string): string[] {
  const ids: string[] = [];
  let parentId = index.byId.get(nodeId)?.parentId ?? null;
  while (parentId !== null) {
    ids.push(parentId);
    parentId = index.byId.get(parentId)?.parentId ?? null;
  }
  return ids;
}

export function toggleSubtree(
  index: TreeIndex,
  selected: ReadonlySet<string>,
  nodeId: string,
  checked: boolean,
): Set<string> {
  const row = index.byId.get(nodeId);
  if (!row || !row.selectable) return new Set(selected);
  const next = new Set(selected);
  for (const id of subtreeIds(index, nodeId)) {
    if (!index.byId.get(id)?.selectable) continue;
    if (checked) next.add(id);
    else next.delete(id);
  }
  if (!checked) {
    for (const ancestorId of ancestorIds(index, nodeId)) {
      next.delete(ancestorId);
    }
  }
  return next;
}

export function toggleAll(
  index: TreeIndex,
  selected: ReadonlySet<string>,
  checked: boolean,
): Set<string> {
  if (!checked) return new Set();
  return new Set([...selected, ...index.selectableIds]);
}

export function deriveSelection(
  index: TreeIndex,
  selected: ReadonlySet<string>,
): SelectionDerivation {
  const states = new Map<string, NodeSelectionState>();
  for (let position = index.rows.length - 1; position >= 0; position -= 1) {
    const row = index.rows[position];
    if (!row.selectable) {
      states.set(row.id, "none");
      continue;
    }
    const selectableChildStates = row.childIds
      .map((childId) => index.byId.get(childId))
      .filter((child): child is TreeIndexRow => child?.selectable === true)
      .map((child) => states.get(child.id) ?? "none");
    if (selectableChildStates.length === 0) {
      states.set(row.id, selected.has(row.id) ? "all" : "none");
      continue;
    }
    if (selectableChildStates.every((state) => state === "all")) {
      states.set(row.id, "all");
    } else if (
      selected.has(row.id) ||
      selectableChildStates.some((state) => state !== "none")
    ) {
      states.set(row.id, "some");
    } else {
      states.set(row.id, "none");
    }
  }

  const targetIds: string[] = [];
  let targetBytes = 0;
  const collect = (nodeId: string) => {
    const row = index.byId.get(nodeId);
    if (!row || !row.selectable) return;
    const state = states.get(nodeId) ?? "none";
    if (state === "all") {
      targetIds.push(nodeId);
      targetBytes += row.node.allocatedBytes;
      return;
    }
    if (state === "some") {
      for (const childId of row.childIds) collect(childId);
    }
  };
  for (const rootId of index.rootIds) collect(rootId);

  const selectedCount = index.selectableIds.reduce((count, id) => {
    const row = index.byId.get(id);
    if (!row) return count;
    const hasSelectableChild = row.childIds.some(
      (childId) => index.byId.get(childId)?.selectable === true,
    );
    if (hasSelectableChild) return count;
    return count + (states.get(id) === "all" ? 1 : 0);
  }, 0);
  const allSelected =
    index.selectableRootIds.length > 0 &&
    index.selectableRootIds.every((id) => states.get(id) === "all");
  const someSelected = index.selectableRootIds.some(
    (id) => (states.get(id) ?? "none") !== "none",
  );

  return {
    states,
    targetIds,
    targetBytes,
    selectedCount,
    allSelected,
    someSelected,
  };
}

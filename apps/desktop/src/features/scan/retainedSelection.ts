import type { NodeSelectionState } from "./treeIndex";
import type { RetainedTreeNode } from "./retainedTreeIndex";

export interface RetainedSelectionDerivation {
  states: Map<string, NodeSelectionState>;
  targetIds: string[];
  targetBytes: number;
  selectableIds: string[];
  selectedCount: number;
  allSelected: boolean;
  someSelected: boolean;
}

export function isRetainedSelectable(node: RetainedTreeNode): boolean {
  return node.item !== null && node.item.kind !== "symlink";
}

export function canToggleRetainedNode(
  node: RetainedTreeNode,
  isRoot: boolean,
): boolean {
  if (isRetainedSelectable(node)) return true;
  if (!isRoot || node.kind === "symlink") return false;
  return hasSelectableDescendant(node);
}

export function toggleRetainedNode(
  roots: readonly RetainedTreeNode[],
  selectedIds: ReadonlySet<string>,
  nodeId: string,
  checked: boolean,
): Set<string> {
  const next = new Set(selectedIds);
  const path = findNodePath(roots, nodeId);
  const node = path?.[path.length - 1];
  if (!path || !node || !canToggleRetainedNode(node, path.length === 1)) {
    return next;
  }
  const ids: string[] = [];
  collectSelectableIds(node, ids);
  for (const id of ids) {
    if (checked) next.add(id);
    else next.delete(id);
  }
  if (!checked) {
    for (const ancestor of path.slice(0, -1)) {
      if (isRetainedSelectable(ancestor)) next.delete(ancestor.id);
    }
  }
  return next;
}

export function toggleAllRetainedNodes(
  roots: readonly RetainedTreeNode[],
  selectedIds: ReadonlySet<string>,
  checked: boolean,
): Set<string> {
  if (!checked) return new Set();
  const next = new Set(selectedIds);
  const ids: string[] = [];
  for (const root of roots) collectSelectableIds(root, ids);
  for (const id of ids) next.add(id);
  return next;
}

export function deriveRetainedSelection(
  roots: readonly RetainedTreeNode[],
  selectedIds: ReadonlySet<string>,
): RetainedSelectionDerivation {
  const states = new Map<string, NodeSelectionState>();
  const targetIds: string[] = [];
  let targetBytes = 0;

  const branchSelectable = new Map<string, boolean>();
  const markBranch = (node: RetainedTreeNode): boolean => {
    let hasSelectable = isRetainedSelectable(node);
    for (const child of node.children) {
      if (markBranch(child)) hasSelectable = true;
    }
    branchSelectable.set(node.id, hasSelectable);
    return hasSelectable;
  };
  for (const root of roots) markBranch(root);

  const computeState = (node: RetainedTreeNode): NodeSelectionState => {
    const selectable = isRetainedSelectable(node);
    const childStates: NodeSelectionState[] = [];
    for (const child of node.children) {
      const childState = computeState(child);
      if (branchSelectable.get(child.id)) childStates.push(childState);
    }

    let state: NodeSelectionState;
    if (selectable) {
      const ownSelected = selectedIds.has(node.id);
      if (ownSelected && childStates.every((child) => child === "all")) {
        state = "all";
      } else if (ownSelected || childStates.some((child) => child !== "none")) {
        state = "some";
      } else {
        state = "none";
      }
    } else if (!branchSelectable.get(node.id)) {
      state = "none";
    } else if (childStates.every((child) => child === "all")) {
      state = "all";
    } else if (childStates.some((child) => child !== "none")) {
      state = "some";
    } else {
      state = "none";
    }
    states.set(node.id, state);
    return state;
  };

  for (const root of roots) computeState(root);

  const collectTargets = (node: RetainedTreeNode) => {
    const state = states.get(node.id) ?? "none";
    if (state === "none") return;
    if (isRetainedSelectable(node) && state === "all" && node.item) {
      targetIds.push(node.item.id);
      targetBytes += node.item.allocatedBytes;
      return;
    }
    for (const child of node.children) collectTargets(child);
  };
  for (const root of roots) collectTargets(root);

  const selectableIds: string[] = [];
  for (const root of roots) collectSelectableIds(root, selectableIds);
  const selectableLeafIds: string[] = [];
  for (const root of roots) collectSelectableLeafIds(root, selectableLeafIds);
  const selectedSelectableCount = selectableIds.reduce(
    (count, id) => count + (selectedIds.has(id) ? 1 : 0),
    0,
  );
  const selectedCount = selectableLeafIds.reduce(
    (count, id) => count + (selectedIds.has(id) ? 1 : 0),
    0,
  );
  const allSelected =
    selectableIds.length > 0 &&
    selectedSelectableCount === selectableIds.length;
  const someSelected = selectedSelectableCount > 0;

  return {
    states,
    targetIds,
    targetBytes,
    selectableIds,
    selectedCount,
    allSelected,
    someSelected,
  };
}

function findNodePath(
  roots: readonly RetainedTreeNode[],
  nodeId: string,
): RetainedTreeNode[] | null {
  for (const root of roots) {
    if (root.id === nodeId) return [root];
    const childPath = findNodePath(root.children, nodeId);
    if (childPath) return [root, ...childPath];
  }
  return null;
}

function collectSelectableIds(node: RetainedTreeNode, ids: string[]) {
  if (isRetainedSelectable(node)) ids.push(node.id);
  for (const child of node.children) collectSelectableIds(child, ids);
}

function collectSelectableLeafIds(node: RetainedTreeNode, ids: string[]) {
  if (node.children.length === 0) {
    if (isRetainedSelectable(node)) ids.push(node.id);
    return;
  }
  for (const child of node.children) collectSelectableLeafIds(child, ids);
}

function hasSelectableDescendant(node: RetainedTreeNode): boolean {
  return node.children.some(
    (child) => isRetainedSelectable(child) || hasSelectableDescendant(child),
  );
}

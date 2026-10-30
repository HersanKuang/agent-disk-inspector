import type { RetainedItem, RetainedKind } from "@/entities/types";

export interface RetainedTreeNode {
  id: string;
  name: string;
  path: string;
  kind: RetainedKind;
  category: string | null;
  item: RetainedItem | null;
  children: RetainedTreeNode[];
  itemCount: number;
}

export interface RetainedTreeRow {
  node: RetainedTreeNode;
  depth: number;
}

export interface RetainedUsage {
  allocatedBytes: number;
  fileCount: number;
  measured: boolean;
}

export interface RetainedPurposeSummary {
  primary: string;
  all: string[];
}

/**
 * 汇总每个保留项树节点的占用与文件数：
 * 命中保留项的行使用该项自身统计值，分组/根节点汇总未重复计算的子项。
 */
export function collectRetainedUsage(
  roots: readonly RetainedTreeNode[],
): Map<string, RetainedUsage> {
  const usages = new Map<string, RetainedUsage>();
  const visit = (node: RetainedTreeNode): RetainedUsage => {
    const childUsages = node.children.map(visit);
    let usage: RetainedUsage;
    if (node.item) {
      usage =
        node.item.kind === "symlink"
          ? { allocatedBytes: 0, fileCount: 0, measured: false }
          : {
              allocatedBytes: node.item.allocatedBytes,
              fileCount: node.item.fileCount,
              measured: true,
            };
    } else {
      usage = childUsages.reduce<RetainedUsage>(
        (total, child) => ({
          allocatedBytes: total.allocatedBytes + child.allocatedBytes,
          fileCount: total.fileCount + child.fileCount,
          measured: total.measured || child.measured,
        }),
        { allocatedBytes: 0, fileCount: 0, measured: false },
      );
    }
    usages.set(node.id, usage);
    return usage;
  };
  for (const root of roots) visit(root);
  return usages;
}

/**
 * 汇总每个保留项树节点的用途：
 * 命中保留项的行使用自身用途，折叠的分组/根节点聚合子树内去重后的用途（按首次出现顺序）。
 */
export function collectRetainedPurposes(
  roots: readonly RetainedTreeNode[],
): Map<string, RetainedPurposeSummary> {
  const purposes = new Map<string, RetainedPurposeSummary>();
  const visit = (node: RetainedTreeNode): string[] => {
    const childPurposes = node.children.flatMap(visit);
    if (node.item) {
      purposes.set(node.id, {
        primary: node.item.purpose,
        all: [node.item.purpose],
      });
      return Array.from(new Set([node.item.purpose, ...childPurposes]));
    }
    const all = Array.from(new Set(childPurposes));
    if (all.length > 0) {
      purposes.set(node.id, { primary: all[0], all });
    }
    return all;
  };
  for (const root of roots) visit(root);
  return purposes;
}

export function buildRetainedTree(
  items: readonly RetainedItem[],
): RetainedTreeNode[] {
  const roots: RetainedTreeNode[] = [];
  const byPath = new Map<string, RetainedTreeNode>();

  for (const item of items) {
    let root = byPath.get(item.rootPath);
    if (!root) {
      root = makeNode(item.rootPath, item.rootPath, "directory");
      root.category = item.category;
      byPath.set(item.rootPath, root);
      roots.push(root);
    }

    let parent = root;
    let currentPath = item.rootPath;
    for (const segment of relativeSegments(item.rootPath, item.path)) {
      currentPath = `${currentPath}/${segment}`;
      let child = byPath.get(currentPath);
      if (!child) {
        child = makeNode(segment, currentPath, "directory");
        byPath.set(currentPath, child);
        parent.children.push(child);
      }
      parent = child;
    }
    parent.item = item;
    parent.kind = item.kind;
    parent.category = item.category;
  }

  for (const root of roots) countItems(root);
  const usages = collectRetainedUsage(roots);
  for (const root of roots) sortChildrenByUsage(root, usages);
  return roots;
}

function sortChildrenByUsage(
  node: RetainedTreeNode,
  usages: ReadonlyMap<string, RetainedUsage>,
): void {
  node.children.sort(
    (left, right) =>
      (usages.get(right.id)?.allocatedBytes ?? 0) -
      (usages.get(left.id)?.allocatedBytes ?? 0),
  );
  for (const child of node.children) sortChildrenByUsage(child, usages);
}

/**
 * 返回目标保留项节点的祖先节点 id 列表（从根到父级）；目标不存在时返回 null。
 */
export function retainedAncestorIds(
  roots: readonly RetainedTreeNode[],
  targetPath: string,
): string[] | null {
  const visit = (
    node: RetainedTreeNode,
    ancestors: string[],
  ): string[] | null => {
    if (node.path === targetPath) return ancestors;
    for (const child of node.children) {
      const found = visit(child, [...ancestors, node.id]);
      if (found) return found;
    }
    return null;
  };
  for (const root of roots) {
    const found = visit(root, []);
    if (found) return found;
  }
  return null;
}

/** 统计保留项树的末级行数：有子项的目录行不计入，仅无子项的目录或文件计为一个。 */
export function countRetainedLeaves(
  roots: readonly RetainedTreeNode[],
): number {
  const visit = (node: RetainedTreeNode): number =>
    node.children.length === 0
      ? 1
      : node.children.reduce((total, child) => total + visit(child), 0);
  return roots.reduce((total, root) => total + visit(root), 0);
}

export function visibleRetainedRows(
  roots: readonly RetainedTreeNode[],
  expandedIds: ReadonlySet<string>,
): RetainedTreeRow[] {
  const rows: RetainedTreeRow[] = [];
  const visit = (node: RetainedTreeNode, depth: number) => {
    rows.push({ node, depth });
    if (node.children.length === 0 || !expandedIds.has(node.id)) return;
    for (const child of node.children) visit(child, depth + 1);
  };
  for (const root of roots) visit(root, 0);
  return rows;
}

function relativeSegments(rootPath: string, path: string): string[] {
  if (path === rootPath) return [];
  const prefix = rootPath.endsWith("/") ? rootPath : `${rootPath}/`;
  const relative = path.startsWith(prefix) ? path.slice(prefix.length) : path;
  return relative.split("/").filter((segment) => segment.length > 0);
}

function makeNode(
  name: string,
  path: string,
  kind: RetainedKind,
): RetainedTreeNode {
  return {
    id: path,
    name,
    path,
    kind,
    category: null,
    item: null,
    children: [],
    itemCount: 0,
  };
}

function countItems(node: RetainedTreeNode): number {
  let count = node.item ? 1 : 0;
  for (const child of node.children) count += countItems(child);
  node.itemCount = count;
  return count;
}

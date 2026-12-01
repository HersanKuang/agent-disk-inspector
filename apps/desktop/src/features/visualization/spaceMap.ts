import type {
  RetainedItem,
  RiskLevel,
  ScanGroup,
  ScanReport,
  ScanTreeNode,
} from "@/entities/types";

export type SpaceMapKind = "cleanable" | "retained" | "other";

export interface SpaceMapFocus {
  kind: "target" | "retained";
  id: string;
}

export interface SpaceMapNode {
  key: string;
  name: string;
  path: string;
  bytes: number;
  fileCount: number;
  risk: RiskLevel | null;
  kind: SpaceMapKind;
  focus: SpaceMapFocus | null;
  children: SpaceMapNode[];
}

export interface SpaceMapData {
  roots: SpaceMapNode[];
  byKey: ReadonlyMap<string, SpaceMapNode>;
  totalBytes: number;
}

export const OTHER_SLACK_NAME = "目录开销与其他";

function sortNodes(nodes: SpaceMapNode[]): SpaceMapNode[] {
  return nodes.sort(
    (left, right) =>
      right.bytes - left.bytes ||
      left.name.localeCompare(right.name, "zh-CN") ||
      left.key.localeCompare(right.key),
  );
}

function buildCleanableNode(
  node: ScanTreeNode,
  key: string,
  risk: RiskLevel,
  byKey: Map<string, SpaceMapNode>,
): SpaceMapNode {
  const mapNode: SpaceMapNode = {
    key,
    name: node.name,
    path: node.path,
    bytes: node.allocatedBytes,
    fileCount: node.fileCount,
    risk,
    kind: "cleanable",
    focus: { kind: "target", id: node.id },
    children: [],
  };
  byKey.set(key, mapNode);

  const children = node.children.map((child) =>
    buildCleanableNode(child, `${key}/${child.id}`, risk, byKey),
  );
  if (node.children.length > 0) {
    const childBytes = children.reduce(
      (total, child) => total + Math.max(0, child.bytes),
      0,
    );
    const slack = Math.max(0, node.allocatedBytes - childBytes);
    if (slack > 0) {
      const slackNode: SpaceMapNode = {
        key: `${key}/~other`,
        name: OTHER_SLACK_NAME,
        path: node.path,
        bytes: slack,
        fileCount: 0,
        risk,
        kind: "other",
        focus: null,
        children: [],
      };
      byKey.set(slackNode.key, slackNode);
      children.push(slackNode);
    }
  }
  mapNode.children = sortNodes(children);
  return mapNode;
}

function buildRetainedNode(
  item: RetainedItem,
  byKey: Map<string, SpaceMapNode>,
): SpaceMapNode {
  const key = `retained:${item.id}`;
  const node: SpaceMapNode = {
    key,
    name: item.name,
    path: item.path,
    bytes: item.allocatedBytes,
    fileCount: item.fileCount,
    risk: null,
    kind: "retained",
    focus: { kind: "retained", id: item.path },
    children: [],
  };
  byKey.set(key, node);
  return node;
}

/**
 * 由当前扫描报告构建空间地图数据：顶层为可清理目标（带完整目录树）与建议保留项（单项色块）。
 * 可清理目录的子项占用之和小于目录本身时，补充“目录开销与其他”色块，保证面积比例真实。
 */
export function buildSpaceMap(
  report: Pick<ScanReport, "groups" | "retained">,
): SpaceMapData {
  const byKey = new Map<string, SpaceMapNode>();
  const roots: SpaceMapNode[] = [];

  for (const group of report.groups as readonly ScanGroup[]) {
    const key = `target:${group.tree.id}`;
    roots.push(buildCleanableNode(group.tree, key, group.risk, byKey));
  }
  for (const item of report.retained) {
    roots.push(buildRetainedNode(item, byKey));
  }
  sortNodes(roots);
  const totalBytes = roots.reduce(
    (total, node) => total + Math.max(0, node.bytes),
    0,
  );

  return { roots, byKey, totalBytes };
}

/** 沿下钻路径返回当前节点的子项；路径为空返回顶层项目，叶子节点返回空列表。 */
export function getSpaceMapChildren(
  data: SpaceMapData,
  zoomPath: readonly string[],
): SpaceMapNode[] {
  if (zoomPath.length === 0) return data.roots;
  const current = data.byKey.get(zoomPath[zoomPath.length - 1]);
  return current?.children ?? [];
}

/** 沿下钻路径返回已下钻的节点列表，用于生成面包屑。 */
export function getSpaceMapTrail(
  data: SpaceMapData,
  zoomPath: readonly string[],
): SpaceMapNode[] {
  const trail: SpaceMapNode[] = [];
  for (const key of zoomPath) {
    const node = data.byKey.get(key);
    if (!node) break;
    trail.push(node);
  }
  return trail;
}

/** 只有存在正占用子项的节点才值得下钻。 */
export function isSpaceMapDrillable(node: SpaceMapNode): boolean {
  return node.children.some((child) => child.bytes > 0);
}

/**
 * 返回色块对应的访达定位目标：可清理树节点映射到扫描节点 id，建议保留项映射到报告路径。
 * “目录开销与其他”是补齐面积的合成色块，不对应真实文件或目录，因此不提供访达定位。
 */
export function getSpaceMapRevealTarget(
  node: SpaceMapNode,
): SpaceMapFocus | null {
  return node.focus;
}

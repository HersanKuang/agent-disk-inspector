import type { ScanApp, ScanGroup } from "@/entities/types";

export interface DonutSlice {
  key: string;
  label: string;
  bytes: number;
  share: number;
  colorClass: string;
  swatchClass: string;
}

export interface DonutArc {
  slice: DonutSlice;
  path: string;
  startAngle: number;
  endAngle: number;
}

export interface DonutLiftGeometry {
  scale: number;
  strokeWidth: number;
}

export interface DonutArcOptions {
  center: number;
  radius: number;
  overlap: number;
}

const FULL_CIRCLE = Math.PI * 2;

function polarPoint(center: number, radius: number, angle: number) {
  return {
    x: center + radius * Math.sin(angle),
    y: center - radius * Math.cos(angle),
  };
}

function formatPoint(point: { x: number; y: number }): string {
  return `${point.x.toFixed(3)} ${point.y.toFixed(3)}`;
}

export function buildDonutArcs(
  slices: DonutSlice[],
  { center, radius, overlap }: DonutArcOptions,
): DonutArc[] {
  if (slices.length === 0) return [];

  if (slices.length === 1) {
    const top = formatPoint(polarPoint(center, radius, 0));
    const bottom = formatPoint(polarPoint(center, radius, Math.PI));
    return [
      {
        slice: slices[0],
        startAngle: 0,
        endAngle: FULL_CIRCLE,
        path: `M ${top} A ${radius} ${radius} 0 1 1 ${bottom} A ${radius} ${radius} 0 1 1 ${top}`,
      },
    ];
  }

  const overlapAngle = overlap / radius;
  const arcs: DonutArc[] = [];
  let startAngle = 0;

  for (const slice of slices) {
    const sweep = slice.share * FULL_CIRCLE;
    const extension = Math.min(overlapAngle, sweep / 2);
    const endAngle = startAngle + sweep + extension;
    const start = polarPoint(center, radius, startAngle);
    const end = polarPoint(center, radius, endAngle);
    const largeArc = sweep + extension > Math.PI ? 1 : 0;

    arcs.push({
      slice,
      startAngle,
      endAngle,
      path: `M ${formatPoint(start)} A ${radius} ${radius} 0 ${largeArc} 1 ${formatPoint(end)}`,
    });
    startAngle += sweep;
  }

  return arcs;
}

export function getDonutLiftGeometry(
  radius: number,
  strokeWidth: number,
  lift: number,
): DonutLiftGeometry {
  // 缩放会同时放大描边宽度，这里预先补偿，让内缘贴合相邻扇区、外缘向外抬起。
  const scale = (radius + lift / 2) / radius;
  return {
    scale,
    strokeWidth: (strokeWidth + lift) / scale,
  };
}

const COLOR_CLASSES = [
  { stroke: "text-chart-1", fill: "bg-chart-1" },
  { stroke: "text-chart-2", fill: "bg-chart-2" },
  { stroke: "text-chart-3", fill: "bg-chart-3" },
  { stroke: "text-chart-4", fill: "bg-chart-4" },
  { stroke: "text-chart-5", fill: "bg-chart-5" },
  { stroke: "text-chart-6", fill: "bg-chart-6" },
  { stroke: "text-chart-7", fill: "bg-chart-7" },
  { stroke: "text-chart-8", fill: "bg-chart-8" },
] as const;

export function buildDonutSlices(
  groups: ScanGroup[],
  apps: readonly ScanApp[],
): DonutSlice[] {
  const appNames = new Map(apps.map((app) => [app.id, app.name]));
  const totals = new Map<string, { label: string; bytes: number }>();
  for (const group of groups) {
    if (group.allocatedBytes <= 0) continue;
    const key = group.appId || group.category || "未分类";
    const label =
      appNames.get(group.appId) || group.category || group.appId || "未分类";
    const existing = totals.get(key);
    if (existing) existing.bytes += group.allocatedBytes;
    else totals.set(key, { label, bytes: group.allocatedBytes });
  }

  const total = [...totals.values()].reduce(
    (sum, entry) => sum + entry.bytes,
    0,
  );
  if (total <= 0) return [];

  const entries = [...totals.entries()].sort(
    (left, right) =>
      right[1].bytes - left[1].bytes ||
      left[1].label.localeCompare(right[1].label, "zh-CN"),
  );

  return entries.map(([key, entry], index) => {
    const colors = COLOR_CLASSES[index % COLOR_CLASSES.length];
    return {
      key,
      label: entry.label,
      bytes: entry.bytes,
      share: entry.bytes / total,
      colorClass: colors.stroke,
      swatchClass: colors.fill,
    };
  });
}

export function formatShare(share: number): string {
  if (!Number.isFinite(share) || share <= 0) return "0%";
  const percent = share * 100;
  if (percent < 0.1) return "<0.1%";
  if (percent < 10) return `${percent.toFixed(1)}%`;
  return `${Math.round(percent)}%`;
}

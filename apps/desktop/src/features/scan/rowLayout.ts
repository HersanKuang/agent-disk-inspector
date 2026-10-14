import type { TreeIndexRow } from "./treeIndex";

export const ROW_HEIGHT = 44;
export const ROOT_ROW_HEIGHT = 60;
export const OVERSCAN = 8;

export function rowHeight(row: Pick<TreeIndexRow, "depth">): number {
  return row.depth === 0 ? ROOT_ROW_HEIGHT : ROW_HEIGHT;
}

export function buildRowOffsets(
  rows: readonly Pick<TreeIndexRow, "depth">[],
): number[] {
  const offsets: number[] = [];
  let total = 0;
  for (const row of rows) {
    offsets.push(total);
    total += rowHeight(row);
  }
  offsets.push(total);
  return offsets;
}

export function visibleRowRange(
  offsets: readonly number[],
  relativeTop: number,
  viewportHeight: number,
  overscan: number,
): { start: number; end: number } {
  const count = offsets.length - 1;
  if (count <= 0) return { start: 0, end: 0 };

  const top = Math.max(0, relativeTop);
  const bottom = top + Math.max(0, viewportHeight);

  let low = 0;
  let high = count;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (offsets[mid + 1] <= top) low = mid + 1;
    else high = mid;
  }
  const firstVisible = low;

  low = firstVisible;
  high = count;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (offsets[mid] < bottom) low = mid + 1;
    else high = mid;
  }
  const lastVisibleExclusive = low;

  return {
    start: Math.max(0, firstVisible - overscan),
    end: Math.min(count, lastVisibleExclusive + overscan),
  };
}

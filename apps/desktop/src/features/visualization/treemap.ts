export interface TreemapItem {
  id: string;
  value: number;
}

export interface TreemapRect {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

interface RectState {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface AreaItem extends TreemapItem {
  area: number;
}

/**
 * Squarified treemap 布局：按 value 降序排列，把面积按比例分配到给定矩形中。
 * 返回的矩形按输入 value 从大到小排列；非正数或非有限值会被忽略。
 */
export function layoutTreemap(
  items: readonly TreemapItem[],
  width: number,
  height: number,
): TreemapRect[] {
  if (!(width > 0) || !(height > 0)) return [];

  const sorted = items
    .filter((item) => Number.isFinite(item.value) && item.value > 0)
    .sort(
      (left, right) =>
        right.value - left.value || left.id.localeCompare(right.id),
    );
  const total = sorted.reduce((sum, item) => sum + item.value, 0);
  if (total <= 0) return [];

  const scale = (width * height) / total;
  const areas: AreaItem[] = sorted.map((item) => ({
    ...item,
    area: item.value * scale,
  }));

  const remaining: RectState = { x: 0, y: 0, width, height };
  const rects: TreemapRect[] = [];
  let row: AreaItem[] = [];
  let index = 0;

  const worstRatio = (candidate: readonly AreaItem[]): number => {
    const side = Math.min(remaining.width, remaining.height);
    if (!(side > 0)) return Number.POSITIVE_INFINITY;
    const sum = candidate.reduce((totalArea, item) => totalArea + item.area, 0);
    if (!(sum > 0)) return Number.POSITIVE_INFINITY;
    const max = Math.max(...candidate.map((item) => item.area));
    const min = Math.min(...candidate.map((item) => item.area));
    const sideSquared = side * side;
    const sumSquared = sum * sum;
    return Math.max(
      (sideSquared * max) / sumSquared,
      sumSquared / (sideSquared * min),
    );
  };

  const layoutRow = () => {
    if (row.length === 0) return;
    const rowArea = row.reduce((totalArea, item) => totalArea + item.area, 0);
    if (remaining.width >= remaining.height) {
      const columnWidth = remaining.height > 0 ? rowArea / remaining.height : 0;
      let y = remaining.y;
      for (const item of row) {
        const itemHeight = columnWidth > 0 ? item.area / columnWidth : 0;
        rects.push({
          id: item.id,
          x: remaining.x,
          y,
          width: columnWidth,
          height: itemHeight,
        });
        y += itemHeight;
      }
      remaining.x += columnWidth;
      remaining.width = Math.max(0, remaining.width - columnWidth);
    } else {
      const rowHeight = remaining.width > 0 ? rowArea / remaining.width : 0;
      let x = remaining.x;
      for (const item of row) {
        const itemWidth = rowHeight > 0 ? item.area / rowHeight : 0;
        rects.push({
          id: item.id,
          x,
          y: remaining.y,
          width: itemWidth,
          height: rowHeight,
        });
        x += itemWidth;
      }
      remaining.y += rowHeight;
      remaining.height = Math.max(0, remaining.height - rowHeight);
    }
    row = [];
  };

  while (index < areas.length) {
    const next = areas[index];
    if (row.length === 0) {
      row.push(next);
      index += 1;
      continue;
    }
    const currentWorst = worstRatio(row);
    const nextWorst = worstRatio([...row, next]);
    if (nextWorst <= currentWorst) {
      row.push(next);
      index += 1;
    } else {
      layoutRow();
    }
  }
  layoutRow();

  return rects;
}

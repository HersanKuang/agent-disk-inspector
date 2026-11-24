import { describe, expect, it } from "vitest";
import { layoutTreemap } from "./treemap";

function totalArea(rects: Array<{ width: number; height: number }>): number {
  return rects.reduce((sum, rect) => sum + rect.width * rect.height, 0);
}

function overlapArea(
  a: { x: number; y: number; width: number; height: number },
  b: { x: number; y: number; width: number; height: number },
): number {
  const width = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
  const height = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
  return width > 0 && height > 0 ? width * height : 0;
}

describe("layoutTreemap", () => {
  it("fills the whole rectangle proportionally for a single item", () => {
    expect(layoutTreemap([{ id: "a", value: 10 }], 300, 200)).toEqual([
      { id: "a", x: 0, y: 0, width: 300, height: 200 },
    ]);
  });

  it("returns an empty list for invalid sizes or no positive values", () => {
    expect(layoutTreemap([], 300, 200)).toEqual([]);
    expect(layoutTreemap([{ id: "a", value: 10 }], 0, 200)).toEqual([]);
    expect(layoutTreemap([{ id: "a", value: 10 }], 300, -1)).toEqual([]);
    expect(
      layoutTreemap(
        [
          { id: "zero", value: 0 },
          { id: "nan", value: Number.NaN },
        ],
        300,
        200,
      ),
    ).toEqual([]);
  });

  it("sorts by value descending and ignores non-positive values", () => {
    const rects = layoutTreemap(
      [
        { id: "small", value: 1 },
        { id: "big", value: 6 },
        { id: "zero", value: 0 },
        { id: "medium", value: 3 },
      ],
      400,
      200,
    );

    expect(rects.map((rect) => rect.id)).toEqual(["big", "medium", "small"]);
    expect(totalArea(rects)).toBeCloseTo(400 * 200, 4);
  });

  it("keeps every rect inside bounds and non-overlapping", () => {
    const items = [
      { id: "a", value: 6 },
      { id: "b", value: 6 },
      { id: "c", value: 4 },
      { id: "d", value: 3 },
      { id: "e", value: 2 },
      { id: "f", value: 2 },
      { id: "g", value: 1 },
    ];
    const width = 1100;
    const height = 500;
    const rects = layoutTreemap(items, width, height);

    expect(rects).toHaveLength(items.length);
    for (const rect of rects) {
      expect(rect.x).toBeGreaterThanOrEqual(-1e-6);
      expect(rect.y).toBeGreaterThanOrEqual(-1e-6);
      expect(rect.width).toBeGreaterThanOrEqual(-1e-6);
      expect(rect.height).toBeGreaterThanOrEqual(-1e-6);
      expect(rect.x + rect.width).toBeLessThanOrEqual(width + 1e-4);
      expect(rect.y + rect.height).toBeLessThanOrEqual(height + 1e-4);
    }
    for (let left = 0; left < rects.length; left += 1) {
      for (let right = left + 1; right < rects.length; right += 1) {
        expect(overlapArea(rects[left], rects[right])).toBeLessThan(1e-3);
      }
    }
    expect(totalArea(rects)).toBeCloseTo(width * height, 2);
  });

  it("gives larger values proportionally larger areas", () => {
    const rects = layoutTreemap(
      [
        { id: "large", value: 75 },
        { id: "small", value: 25 },
      ],
      200,
      100,
    );

    const large = rects.find((rect) => rect.id === "large");
    const small = rects.find((rect) => rect.id === "small");
    expect(large).toBeDefined();
    expect(small).toBeDefined();
    expect((large?.width ?? 0) * (large?.height ?? 0)).toBeCloseTo(15000, 2);
    expect((small?.width ?? 0) * (small?.height ?? 0)).toBeCloseTo(5000, 2);
  });
});

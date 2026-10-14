import { describe, expect, it } from "vitest";
import {
  OVERSCAN,
  ROW_HEIGHT,
  ROOT_ROW_HEIGHT,
  buildRowOffsets,
  rowHeight,
  visibleRowRange,
} from "./rowLayout";

describe("rowHeight", () => {
  it("uses the taller layout for top-level rows", () => {
    expect(rowHeight({ depth: 0 })).toBe(ROOT_ROW_HEIGHT);
    expect(rowHeight({ depth: 1 })).toBe(ROW_HEIGHT);
    expect(rowHeight({ depth: 3 })).toBe(ROW_HEIGHT);
  });
});

describe("buildRowOffsets", () => {
  it("accumulates mixed row heights", () => {
    const offsets = buildRowOffsets([
      { depth: 0 },
      { depth: 1 },
      { depth: 1 },
      { depth: 0 },
    ]);

    expect(offsets).toEqual([
      0,
      ROOT_ROW_HEIGHT,
      ROOT_ROW_HEIGHT + ROW_HEIGHT,
      ROOT_ROW_HEIGHT + ROW_HEIGHT * 2,
      ROOT_ROW_HEIGHT * 2 + ROW_HEIGHT * 2,
    ]);
  });

  it("returns a single zero offset for an empty list", () => {
    expect(buildRowOffsets([])).toEqual([0]);
  });
});

describe("visibleRowRange", () => {
  const rows = Array.from({ length: 10 }, (_, index) => ({
    depth: index % 4 === 0 ? 0 : 1,
  }));
  const offsets = buildRowOffsets(rows);

  it("returns no rows when there is nothing to render", () => {
    expect(visibleRowRange([0], 0, 480, OVERSCAN)).toEqual({
      start: 0,
      end: 0,
    });
  });

  it("renders the first viewport with overscan", () => {
    const range = visibleRowRange(offsets, 0, ROOT_ROW_HEIGHT + ROW_HEIGHT, 1);

    expect(range).toEqual({ start: 0, end: 3 });
  });

  it("accounts for tall top-level rows when scrolling", () => {
    const range = visibleRowRange(offsets, ROOT_ROW_HEIGHT, ROW_HEIGHT * 2, 0);

    expect(range).toEqual({ start: 1, end: 3 });
  });

  it("clamps the window at the bottom of the list", () => {
    const total = offsets[offsets.length - 1];
    const range = visibleRowRange(offsets, total - ROW_HEIGHT, ROW_HEIGHT, 2);

    expect(range).toEqual({ start: 7, end: 10 });
  });
});

import { describe, expect, it } from "vitest";
import { clampMenuPosition } from "./menuPosition";

describe("clampMenuPosition", () => {
  it("keeps the menu at the pointer when it fits", () => {
    expect(clampMenuPosition(200, 160, 176, 80, 1200, 800)).toEqual({
      left: 200,
      top: 160,
    });
  });

  it("clamps the menu inside the viewport near the right and bottom edges", () => {
    expect(clampMenuPosition(1190, 790, 176, 80, 1200, 800)).toEqual({
      left: 1016,
      top: 712,
    });
  });

  it("clamps negative coordinates to the viewport margin", () => {
    expect(clampMenuPosition(-20, -40, 176, 80, 1200, 800)).toEqual({
      left: 8,
      top: 8,
    });
  });

  it("keeps the margin when the viewport is smaller than the menu", () => {
    expect(clampMenuPosition(40, 40, 176, 80, 150, 70)).toEqual({
      left: 8,
      top: 8,
    });
  });
});

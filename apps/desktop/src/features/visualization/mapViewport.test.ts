import { describe, expect, it } from "vitest";
import {
  FALLBACK_MAP_VIEWPORT,
  getTileLabelVisibility,
  resolveMapViewport,
} from "./mapViewport";

describe("resolveMapViewport", () => {
  it("rounds measured px sizes to integers", () => {
    expect(resolveMapViewport(1004.4, 638.6)).toEqual({
      width: 1004,
      height: 639,
    });
  });

  it("falls back while the canvas is not measured yet", () => {
    expect(resolveMapViewport(0, 0)).toBe(FALLBACK_MAP_VIEWPORT);
    expect(resolveMapViewport(Number.NaN, 320)).toBe(FALLBACK_MAP_VIEWPORT);
    expect(resolveMapViewport(800, -12)).toBe(FALLBACK_MAP_VIEWPORT);
  });

  it("keeps the measured viewport as soon as both sides are positive", () => {
    expect(resolveMapViewport(1, 1)).toEqual({ width: 1, height: 1 });
  });
});

describe("getTileLabelVisibility", () => {
  it("hides both labels on small tiles", () => {
    expect(getTileLabelVisibility(63, 29)).toEqual({
      showName: false,
      showBytes: false,
    });
  });

  it("shows the name on tiles wide and tall enough for one line", () => {
    expect(getTileLabelVisibility(64, 30)).toEqual({
      showName: true,
      showBytes: false,
    });
    expect(getTileLabelVisibility(95, 47)).toEqual({
      showName: true,
      showBytes: false,
    });
  });

  it("shows both name and bytes on larger tiles", () => {
    expect(getTileLabelVisibility(96, 48)).toEqual({
      showName: true,
      showBytes: true,
    });
  });
});

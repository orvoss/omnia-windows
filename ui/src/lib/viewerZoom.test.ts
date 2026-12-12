import { describe, expect, it } from "vitest";
import { MAX_ZOOM, MIN_ZOOM, clampZoom, nextZoom } from "./viewerZoom";

describe("media viewer zoom", () => {
  it("zooms a mouse wheel notch by about 1.15×", () => {
    expect(nextZoom(1, -100, 0, false)).toBeCloseTo(1.15, 5);
    expect(nextZoom(2, 100, 0, false)).toBeCloseTo(2 / 1.15, 5);
  });

  it("counts line and page wheels in pixels", () => {
    expect(nextZoom(1, -3, 1, false)).toBeCloseTo(nextZoom(1, -48, 0, false), 10);
    expect(nextZoom(1, -1, 2, false)).toBeCloseTo(nextZoom(1, -100, 0, false), 10);
  });

  it("zooms in proportion to small trackpad deltas", () => {
    const small = nextZoom(1, -2, 0, false);
    expect(small).toBeGreaterThan(1);
    expect(small).toBeLessThan(1.01);
    // Many small events add up to what one big one would do.
    let z = 1;
    for (let i = 0; i < 50; i++) z = nextZoom(z, -2, 0, false);
    expect(z).toBeCloseTo(nextZoom(1, -100, 0, false), 5);
  });

  it("caps one event, so momentum can't snap to the limit", () => {
    expect(nextZoom(1, -5000, 0, false)).toBeCloseTo(1.15, 5);
    expect(nextZoom(1, -50, 1, false)).toBeCloseTo(1.15, 5);
  });

  it("pinches (ctrlKey) faster per pixel", () => {
    expect(nextZoom(1, -10, 0, true)).toBeGreaterThan(nextZoom(1, -10, 0, false));
    expect(nextZoom(1, -10, 0, true)).toBeCloseTo(Math.exp(0.1), 5);
    expect(nextZoom(2, 10, 0, true)).toBeLessThan(2);
  });

  it("stays between the limits", () => {
    expect(nextZoom(MIN_ZOOM, 100, 0, false)).toBe(MIN_ZOOM);
    expect(nextZoom(MAX_ZOOM, -100, 0, false)).toBe(MAX_ZOOM);
    expect(nextZoom(5.9, -100, 0, true)).toBe(MAX_ZOOM);
    expect(nextZoom(1, 0, 0, false)).toBe(1);
    expect(clampZoom(0.3)).toBe(MIN_ZOOM);
    expect(clampZoom(12)).toBe(MAX_ZOOM);
    expect(clampZoom(2.5)).toBe(2.5);
  });
});

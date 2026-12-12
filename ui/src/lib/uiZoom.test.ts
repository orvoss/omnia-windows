import { describe, expect, it } from "vitest";
import { MAX_UI_ZOOM, MIN_UI_ZOOM, stepUiZoom } from "./uiZoom";

describe("window zoom", () => {
  it("steps by a tenth", () => {
    expect(stepUiZoom(1, "zoom-in")).toBe(1.1);
    expect(stepUiZoom(1.1, "zoom-in")).toBe(1.2);
    expect(stepUiZoom(1, "zoom-out")).toBe(0.9);
    expect(stepUiZoom(1.3, "zoom-reset")).toBe(1);
  });

  it("doesn't drift over many steps", () => {
    let z = 1;
    for (let i = 0; i < 3; i++) z = stepUiZoom(z, "zoom-in");
    for (let i = 0; i < 3; i++) z = stepUiZoom(z, "zoom-out");
    expect(z).toBe(1);
  });

  it("stays between the limits", () => {
    expect(stepUiZoom(MAX_UI_ZOOM, "zoom-in")).toBe(MAX_UI_ZOOM);
    expect(stepUiZoom(MIN_UI_ZOOM, "zoom-out")).toBe(MIN_UI_ZOOM);
  });
});

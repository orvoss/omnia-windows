import { describe, expect, it } from "vitest";
import { sideScrollDelta } from "./sideScroll";
import { clampListWidth, DEFAULT_LIST_WIDTH, MAX_LIST_WIDTH, MIN_LIST_WIDTH } from "./listWidth";

const row = (scrollLeft: number) => ({ scrollLeft, scrollWidth: 1000, clientWidth: 300 });
const wheel = (deltaY: number, deltaX = 0, deltaMode = 0) => ({ deltaX, deltaY, deltaMode });

describe("sideScrollDelta", () => {
  it("turns the vertical wheel into sideways scrolling", () => {
    expect(sideScrollDelta(wheel(100), row(0))).toBe(100);
    expect(sideScrollDelta(wheel(-100), row(200))).toBe(-100);
  });

  it("scales wheels that count lines or pages", () => {
    expect(sideScrollDelta(wheel(3, 0, 1), row(0))).toBe(48);
    expect(sideScrollDelta(wheel(1, 0, 2), row(0))).toBe(300);
  });

  it("leaves a touchpad's sideways swipe to the browser", () => {
    expect(sideScrollDelta(wheel(10, 40), row(100))).toBeNull();
  });

  it("does nothing on a row that fits or is already at that end", () => {
    expect(sideScrollDelta(wheel(100), { scrollLeft: 0, scrollWidth: 300, clientWidth: 300 })).toBeNull();
    expect(sideScrollDelta(wheel(-100), row(0))).toBeNull();
    expect(sideScrollDelta(wheel(100), row(700))).toBeNull();
  });
});

describe("clampListWidth", () => {
  it("keeps the width between its limits", () => {
    expect(clampListWidth(100, 2000, 72)).toBe(MIN_LIST_WIDTH);
    expect(clampListWidth(900, 2000, 72)).toBe(MAX_LIST_WIDTH);
    expect(clampListWidth(DEFAULT_LIST_WIDTH, 2000, 72)).toBe(DEFAULT_LIST_WIDTH);
  });

  it("leaves the chat room in a narrow window, but never goes under the minimum", () => {
    expect(clampListWidth(500, 900, 72)).toBe(900 - 72 - 360);
    expect(clampListWidth(500, 600, 72)).toBe(MIN_LIST_WIDTH);
  });
});

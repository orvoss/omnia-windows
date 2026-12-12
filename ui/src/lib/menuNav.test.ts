import { describe, expect, it } from "vitest";
import { inSafeTriangle, placeMenu, placeSubmenu, stepIndex } from "./menuNav";

const win = { width: 1000, height: 700 };
const size = { width: 200, height: 300 };
const item = { left: 100, top: 100, right: 300, bottom: 130 };

describe("menu placement", () => {
  it("opens a menu where the click was", () => {
    expect(placeMenu({ x: 50, y: 60 }, size, win)).toEqual({ left: 50, top: 60 });
  });
  it("moves a menu back inside the window", () => {
    expect(placeMenu({ x: 950, y: 650 }, size, win)).toEqual({ left: 796, top: 396 });
    expect(placeMenu({ x: -5, y: -5 }, size, win)).toEqual({ left: 4, top: 4 });
  });
  it("right-aligns a menu to its anchor and clamps it inside the window", () => {
    expect(placeMenu({ x: 350, y: 60 }, size, win, "right")).toEqual({ left: 150, top: 60 });
    expect(placeMenu({ x: 100, y: 60 }, size, win, "right")).toEqual({ left: 4, top: 60 });
  });
  it("puts a submenu on the right of its item, its first item level with the parent", () => {
    expect(placeSubmenu(item, size, win)).toEqual({ left: 304, top: 94, side: "right" });
  });
  it("flips a submenu to the left side when it would leave the window", () => {
    const near = { left: 700, top: 100, right: 900, bottom: 130 };
    expect(placeSubmenu(near, size, win)).toEqual({ left: 496, top: 94, side: "left" });
  });
  it("flips a submenu up when it would leave at the bottom", () => {
    const low = { left: 100, top: 600, right: 300, bottom: 630 };
    const placed = placeSubmenu(low, size, win);
    expect(placed.side).toBe("right");
    expect(placed.top + size.height).toBe(636);
  });
  it("keeps a tall submenu inside the window", () => {
    const placed = placeSubmenu(item, { width: 200, height: 900 }, win);
    expect(placed.top).toBe(4);
  });
});

describe("the safe triangle", () => {
  // A submenu on the right of the parent, its left edge at x = 304, from y = 94 to 394.
  const submenu = { left: 304, top: 94, right: 504, bottom: 394 };
  const from = { x: 250, y: 115 };
  it("holds a pointer heading diagonally down into the submenu", () => {
    expect(inSafeTriangle({ x: 280, y: 160 }, from, submenu, "right")).toBe(true);
  });
  it("lets go of a pointer heading straight down the parent", () => {
    expect(inSafeTriangle({ x: 250, y: 200 }, from, submenu, "right")).toBe(false);
  });
  it("lets go of a pointer going away from the submenu", () => {
    expect(inSafeTriangle({ x: 150, y: 115 }, from, submenu, "right")).toBe(false);
  });
  it("holds nothing when the triangle has no area", () => {
    const flat = { left: 304, top: 0, right: 304, bottom: 0 };
    expect(inSafeTriangle({ x: 0, y: 0 }, { x: 0, y: 0 }, flat, "right")).toBe(false);
  });
  it("works for a submenu on the left", () => {
    const left = { left: 0, top: 94, right: 200, bottom: 394 };
    expect(inSafeTriangle({ x: 230, y: 160 }, { x: 250, y: 115 }, left, "left")).toBe(true);
    expect(inSafeTriangle({ x: 260, y: 250 }, { x: 250, y: 115 }, left, "left")).toBe(false);
  });
});

describe("arrow keys", () => {
  it("steps and wraps round", () => {
    expect(stepIndex(0, 3, 1)).toBe(1);
    expect(stepIndex(2, 3, 1)).toBe(0);
    expect(stepIndex(0, 3, -1)).toBe(2);
  });
  it("starts at the first going down and the last going up when nothing has focus", () => {
    expect(stepIndex(-1, 3, 1)).toBe(0);
    expect(stepIndex(-1, 3, -1)).toBe(2);
  });
  it("has nowhere to go with no items", () => {
    expect(stepIndex(-1, 0, 1)).toBe(-1);
  });
});

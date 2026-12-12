// The geometry and keys of the context menu's nested menus (components/Overlays.tsx): where a menu or a submenu
// goes so it stays inside the window, whether the pointer is heading for an open submenu (so moving diagonally into
// it doesn't close it), and which item an arrow key lands on.

export type Box = { left: number; top: number; right: number; bottom: number };
export type Point = { x: number; y: number };
export type Size = { width: number; height: number };

/** The space kept between a menu and the window's edge. */
const MARGIN = 4;
/** The menu's padding: a submenu's first item lines up with the item that opened it. */
const PADDING = 6;
/** How far a submenu overlaps the menu that opened it. */
const OVERLAP = 2;

/** Where a menu opened at the point goes: left- or right-aligned to `at.x`, moved back inside the window if it would overflow. */
export function placeMenu(at: Point, size: Size, win: Size, align: "left" | "right" = "left"): { left: number; top: number } {
  const x = align === "right" ? at.x - size.width : at.x;
  return {
    left: Math.max(MARGIN, Math.min(x, win.width - size.width - MARGIN)),
    top: Math.max(MARGIN, Math.min(at.y, win.height - size.height - MARGIN)),
  };
}

/**
 * Where a submenu goes: beside the item `parent` that opened it, on its right, flipped to its left when it
 * would leave the window, and flipped up (its bottom on the item's bottom) when it would leave at the bottom.
 */
export function placeSubmenu(parent: Box, size: Size, win: Size): { left: number; top: number; side: "right" | "left" } {
  let side: "right" | "left" = "right";
  let left = parent.right + PADDING - OVERLAP;
  if (left + size.width > win.width - MARGIN) {
    side = "left";
    left = parent.left - PADDING - size.width + OVERLAP;
  }
  let top = parent.top - PADDING;
  if (top + size.height > win.height - MARGIN) top = parent.bottom + PADDING - size.height;
  return {
    left: Math.max(MARGIN, Math.min(left, win.width - size.width - MARGIN)),
    top: Math.max(MARGIN, Math.min(top, win.height - size.height - MARGIN)),
    side,
  };
}

const cross = (a: Point, b: Point, c: Point) => (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);

/**
 * Whether the pointer `p` is inside the triangle from `from` (where it left the item that opened the submenu) to the
 * submenu's near edge (its left edge when the submenu is on the right, its right edge when on the left). While it is,
 * the pointer is on its way into the submenu and the menu doesn't switch to the item it passes over.
 */
export function inSafeTriangle(p: Point, from: Point, submenu: Box, side: "right" | "left"): boolean {
  const x = side === "right" ? submenu.left : submenu.right;
  const a = { x, y: submenu.top };
  const b = { x, y: submenu.bottom };
  // No area (the pointer left the item level with the submenu's edge): nothing to be heading through.
  if (cross(from, a, b) === 0) return false;
  const d1 = cross(from, a, p);
  const d2 = cross(a, b, p);
  const d3 = cross(b, from, p);
  const negative = d1 < 0 || d2 < 0 || d3 < 0;
  const positive = d1 > 0 || d2 > 0 || d3 > 0;
  return !(negative && positive);
}

/** The index the arrow keys land on: the next (1) or previous (-1) of `count` items, going round; none at all gives -1. */
export function stepIndex(current: number, count: number, step: 1 | -1): number {
  if (count === 0) return -1;
  if (current < 0) return step === 1 ? 0 : count - 1;
  return (current + step + count) % count;
}

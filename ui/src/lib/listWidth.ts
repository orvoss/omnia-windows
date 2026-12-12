// The chat list's width: dragged at its right edge (or moved with the arrow keys on that edge), kept on this computer
// (localStorage). Double-click puts it back.

import { createSignal } from "solid-js";

const KEY = "omnia.listWidth";
export const DEFAULT_LIST_WIDTH = 340;
export const MIN_LIST_WIDTH = 260;
export const MAX_LIST_WIDTH = 600;
/** What the chat beside it keeps at least. */
const MIN_CHAT_WIDTH = 360;
/** One arrow key press. */
export const LIST_WIDTH_STEP = 16;

/** The width to use for `wanted` in a window `windowWidth` wide with `views` px of rail beside the list. */
export function clampListWidth(wanted: number, windowWidth: number, views: number): number {
  const room = windowWidth - views - MIN_CHAT_WIDTH;
  const max = Math.max(MIN_LIST_WIDTH, Math.min(MAX_LIST_WIDTH, room));
  return Math.round(Math.min(max, Math.max(MIN_LIST_WIDTH, wanted)));
}

function read(): number {
  try {
    const saved = Number(localStorage.getItem(KEY));
    return Number.isFinite(saved) && saved >= MIN_LIST_WIDTH && saved <= MAX_LIST_WIDTH ? saved : DEFAULT_LIST_WIDTH;
  } catch {
    return DEFAULT_LIST_WIDTH;
  }
}

const [width, setWidth] = createSignal(read());

/** The width the user chose (before fitting it to the window). */
export const listWidth = width;

export function setListWidth(px: number) {
  setWidth(px);
  try {
    if (px === DEFAULT_LIST_WIDTH) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, String(px));
  } catch {
    // Not kept; the width still applies until omnia restarts.
  }
}

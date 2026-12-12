// The small popover a message's React button opens (the favourite reactions and a "+"), and the anchored emoji picker
// the "+" (and the message menu's "+") opens, instead of a full-screen dialog. Drawn by components/ReactPopover.tsx.

import { createSignal } from "solid-js";

/** Where the popover is anchored: the button's box, or a point (a menu opened at the pointer: width and height 0). */
export type Anchor = { left: number; top: number; bottom: number; right: number };

export type ReactPopoverState = {
  anchor: Anchor;
  /** The favourite reactions (those the network takes), and which are the user's already. */
  keys: string[];
  chosen: string[];
  /** The reactions the network takes, or null for any. */
  allowed: string[] | null;
  /** The emoji picker is showing instead of the favourites. */
  picker: boolean;
  onSelect: (key: string) => void;
};

const [state, setState] = createSignal<ReactPopoverState | null>(null);

export const reactPopover = state;

export const anchorOf = (box: Pick<DOMRect, "left" | "top" | "bottom" | "right">): Anchor => ({
  left: box.left,
  top: box.top,
  bottom: box.bottom,
  right: box.right,
});

/** The favourites and a "+" under the anchor. */
export function openReactPopover(next: Omit<ReactPopoverState, "picker">): void {
  setState({ ...next, picker: false });
}

/** The anchored emoji picker straight away (the message menu's "+"). */
export function openReactPicker(next: Pick<ReactPopoverState, "anchor" | "allowed" | "onSelect">): void {
  setState({ ...next, keys: [], chosen: [], picker: true });
}

/** From the favourites to the picker, in the same place. */
export function showReactPicker(): void {
  setState((s) => (s ? { ...s, picker: true } : s));
}

export function closeReactPopover(): void {
  setState(null);
}

/**
 * Where a popover of `width` x `height` goes: below the anchor, left edges together, or above it when there's no room
 * below, kept inside the window.
 */
export function popoverPosition(
  anchor: Anchor,
  size: { width: number; height: number },
  view: { width: number; height: number },
  gap = 4,
  margin = 8,
): { left: number; top: number } {
  const left = Math.max(margin, Math.min(anchor.left, view.width - size.width - margin));
  const below = anchor.bottom + gap;
  const above = anchor.top - gap - size.height;
  const top = below + size.height + margin <= view.height || above < margin ? below : above;
  return { left, top: Math.max(margin, Math.min(top, view.height - size.height - margin)) };
}

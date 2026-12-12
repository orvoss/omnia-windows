// Rows that scroll sideways (pinned chats, statuses, filter chips) take the mouse wheel too: a mouse only has the
// vertical wheel, and Shift+wheel or the thin scrollbar is all it would have otherwise. A touchpad's own sideways
// swipe is left to the browser.

/** Pixels per line or page for wheels that report those instead of pixels. */
const LINE = 16;

/**
 * How far a wheel event should scroll the row sideways, or null to leave the event alone: a mostly sideways swipe, a
 * row that doesn't overflow, or one already at the end the wheel is pushing towards.
 */
export function sideScrollDelta(
  e: Pick<WheelEvent, "deltaX" | "deltaY" | "deltaMode">,
  row: { scrollLeft: number; scrollWidth: number; clientWidth: number },
): number | null {
  if (Math.abs(e.deltaX) >= Math.abs(e.deltaY) || e.deltaY === 0) return null;
  const max = row.scrollWidth - row.clientWidth;
  if (max <= 0) return null;
  const delta = e.deltaMode === 1 ? e.deltaY * LINE : e.deltaMode === 2 ? e.deltaY * row.clientWidth : e.deltaY;
  if ((delta < 0 && row.scrollLeft <= 0) || (delta > 0 && row.scrollLeft >= max)) return null;
  return delta;
}

/** `ref` for a sideways row: the vertical wheel scrolls it. */
export function wheelScrollsSideways(row: HTMLElement) {
  row.addEventListener(
    "wheel",
    (e) => {
      const delta = sideScrollDelta(e, row);
      if (delta === null) return;
      e.preventDefault();
      row.scrollLeft += delta;
    },
    { passive: false },
  );
}

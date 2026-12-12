// Pure helpers for virtualizing the chat timeline: per-kind height estimates, scroll distances,
// prepend-anchoring detection, and event lookup (including items grouped inside albums).

import type { TimelineEntry } from "./core";
import type { Position } from "./groups";

/** Extra rows rendered above and below the viewport to keep fast scrolling smooth. */
export const TIMELINE_OVERSCAN = 14;
/** Top and bottom padding inside the virtualized timeline container (px). */
export const TIMELINE_PADDING_Y = 12;
/** Within this distance from the bottom (px), incoming messages keep the timeline pinned to the bottom. */
export const STICK_TO_BOTTOM_PX = 80;

/**
 * Estimates a timeline row's initial height (px) before `measureElement` reports its real layout size.
 * Closer estimates reduce scroll jump while fast-scrolling or prepending older history.
 */
export function estimateTimelineRowHeight(entry: TimelineEntry | undefined, pos?: Position): number {
  if (!entry) return 48;
  switch (entry.kind) {
    case "dayDivider":
      return entry.timeGap ? 32 : 44;
    case "timelineStart":
      return 34;
    case "readMarker":
      return 28;
    case "event": {
      if (entry.content.type === "info") return 32;
      let height: number;
      switch (entry.content.type) {
        case "image":
        case "video":
        case "album":
          height = 260 + (entry.content.caption ? 28 : 0);
          break;
        case "sticker":
          height = 156;
          break;
        case "poll":
          height = 110 + entry.content.answers.length * 42;
          break;
        case "location":
          height = 210;
          break;
        case "audio":
          height = 64;
          break;
        case "file":
          height = 68;
          break;
        case "text":
        case "emote":
        case "notice": {
          const extraLines = Math.min(8, Math.floor(entry.content.body.length / 60));
          height = 44 + extraLines * 20;
          break;
        }
        default:
          height = 44;
          break;
      }
      if (entry.call) height = Math.max(height, 112);
      if (entry.replyTo) height += 44;
      if (entry.reactions.length > 0) height += 30;
      if (entry.threadReplies > 0 || entry.inThread) height += 22;
      if (entry.readBy.length > 0) height += 20;
      if (pos?.first) {
        height += 10;
        if (!entry.own) height += 18;
      }
      return height;
    }
  }
}

/** Distance from the top and bottom edges of a standard top-down scroll container. */
export function scrollDistances(scrollTop: number, scrollHeight: number, clientHeight: number): { fromTop: number; fromBottom: number } {
  const fromTop = Math.max(0, scrollTop);
  const fromBottom = Math.max(0, scrollHeight - clientHeight - scrollTop);
  return { fromTop, fromBottom };
}

/** Whether the scroll position is close enough to the bottom to auto-follow new messages. */
export function isNearBottom(scrollTop: number, scrollHeight: number, clientHeight: number, threshold = STICK_TO_BOTTOM_PX): boolean {
  return scrollDistances(scrollTop, scrollHeight, clientHeight).fromBottom <= threshold;
}

/**
 * Number of rows prepended at the top between `prevIds` and `nextIds`, or `0` if the list was reset,
 * shrunk, or only appended to.
 */
export function prependedRowCount(prevIds: readonly string[], nextIds: readonly string[]): number {
  if (prevIds.length === 0 || nextIds.length <= prevIds.length) return 0;
  const idx = nextIds.indexOf(prevIds[0]);
  return idx > 0 ? idx : 0;
}

/** Sum of estimated heights for the first `count` rows (used to anchor scrollTop on prepend). */
export function estimatePrependedHeight(rows: readonly TimelineEntry[], rowPositions: readonly Position[], count: number): number {
  const limit = Math.min(count, rows.length);
  let total = 0;
  for (let i = 0; i < limit; i++) {
    total += estimateTimelineRowHeight(rows[i], rowPositions[i]);
  }
  return total;
}

/**
 * Finds the row index for `eventId` in `rows`, matching both standalone events and individual
 * photos/videos grouped into an album row. Returns `-1` when not currently loaded.
 */
export function findEventRowIndex(rows: readonly TimelineEntry[], eventId: string): number {
  for (let i = 0; i < rows.length; i++) {
    const entry = rows[i];
    if (entry.kind !== "event") continue;
    if (entry.eventId === eventId) return i;
    if (entry.content.type === "album" && entry.content.items.some((item) => item.eventId === eventId)) {
      return i;
    }
  }
  return -1;
}

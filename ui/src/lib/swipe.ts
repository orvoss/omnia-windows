// Swiping a chat's row (omnia-android's `OmniaSwipeableRoomRow`): a shortcut on the chat list. On the desktop it's a
// two-finger horizontal swipe on the touchpad, which arrives as wheel events with `deltaX`. Right (the row dragged
// to the right) marks the chat read or unread and the row springs back; left archives it (unarchives it in the
// Archive view). The row shows a coloured background with an icon and a label, and a tick once past the threshold.
// The action runs when the fingers lift (the wheel events stop). Vertical scrolling is never taken.

import type { ChatRow } from "./core";
import { isMac } from "./platform";

/** How far (px) the row has to be dragged for the action to run. */
export const THRESHOLD = 90;
/** The furthest the row is dragged. */
export const MAX_OFFSET = 150;
/** The swipe ends when no wheel event has come for this long (ms). */
export const IDLE_MS = 140;
/** After an action, horizontal wheel events are ignored for this long (ms): the touchpad's momentum goes on after the fingers lift. */
export const COOLDOWN_MS = 500;
/** macOS trackpads keep sending momentum for longer than that after the fingers lift. */
export const MAC_COOLDOWN_MS = 900;

/** The cooldown after a swipe's action on this computer (ms). */
export function cooldownMs(mac = isMac()): number {
  return mac ? MAC_COOLDOWN_MS : COOLDOWN_MS;
}

export type Swipe = "toggleRead" | "toggleArchive";

/** Whether the row takes swipes: chats only, not a folder or an invite (and not the pinned circles, which aren't rows). */
export function canSwipe(row: Pick<ChatRow, "folder" | "invited">): boolean {
  return !row.folder && !row.invited;
}

/**
 * The row's offset after a wheel event, or null if the event isn't a horizontal swipe (it's left to scroll the list).
 * `offset` is positive when the row is dragged to the right. With a touchpad's natural scrolling the content follows
 * the fingers, so a swipe to the right has a negative `deltaX`: the offset is the opposite of it. Mouse wheels (line
 * or page steps, or Shift held) aren't swipes.
 */
export function offsetAfterWheel(
  offset: number,
  e: { deltaX: number; deltaY: number; deltaMode: number; shiftKey: boolean },
): number | null {
  if (e.deltaMode !== 0 || e.shiftKey || e.deltaX === 0) return null;
  // A swipe that's under way keeps going while it's mostly sideways; one starts only when it clearly is.
  const sideways = Math.abs(e.deltaX) > Math.abs(e.deltaY) * (offset === 0 ? 1.5 : 1);
  if (!sideways) return null;
  return Math.max(-MAX_OFFSET, Math.min(MAX_OFFSET, offset - e.deltaX));
}

/** The swipe an offset amounts to, if it's past the threshold. */
export function swipeAt(offset: number): Swipe | null {
  if (offset >= THRESHOLD) return "toggleRead";
  if (offset <= -THRESHOLD) return "toggleArchive";
  return null;
}

const hasNewContent = (r: Pick<ChatRow, "unread" | "mentions" | "notifications" | "markedUnread">) =>
  r.unread > 0 || r.mentions > 0 || r.notifications > 0 || r.markedUnread;

/** What the swipe is called on the row, for `swipe` of `row`. */
export function swipeLabel(swipe: Swipe, row: Pick<ChatRow, "unread" | "mentions" | "notifications" | "markedUnread" | "archived">): string {
  if (swipe === "toggleRead") return hasNewContent(row) ? "Mark as read" : "Mark as unread";
  return row.archived ? "Unarchive" : "Archive";
}

/** What a swipe does to the chat: the calls to make. `ids` are the chat's rooms. */
export function swipeAction(
  swipe: Swipe,
  row: Pick<ChatRow, "roomId" | "mergedRoomIds" | "unread" | "mentions" | "notifications" | "markedUnread" | "archived">,
): { kind: "read"; rooms: string[]; read: boolean } | { kind: "archive"; room: string; archived: boolean } {
  if (swipe === "toggleRead") return { kind: "read", rooms: [row.roomId, ...row.mergedRoomIds], read: hasNewContent(row) };
  return { kind: "archive", room: row.roomId, archived: !row.archived };
}

// How a timeline's messages join into groups: the sender's name above a group, the bubble's tail on its last.

import type { EventEntry, TimelineEntry } from "./core";

/** Messages further apart than this start a new group. */
export const GROUP_GAP_MS = 5 * 60 * 1000;

export type Position = { first: boolean; last: boolean };

function isBubble(e: TimelineEntry | undefined): e is EventEntry {
  return e?.kind === "event" && e.content.type !== "info";
}

function joins(a: TimelineEntry | undefined, b: TimelineEntry | undefined): boolean {
  return isBubble(a) && isBubble(b) && a.sender === b.sender && Math.abs(b.timestamp - a.timestamp) <= GROUP_GAP_MS;
}

/** Where entry `i` sits in its group. Day dividers and room changes break groups. */
export function position(list: readonly TimelineEntry[], i: number): Position {
  return { first: !joins(list[i - 1], list[i]), last: !joins(list[i], list[i + 1]) };
}

/** Precomputes group positions for every entry in `list` in a single O(n) pass. */
export function positions(list: readonly TimelineEntry[]): Position[] {
  const result: Position[] = new Array(list.length);
  for (let i = 0; i < list.length; i++) {
    result[i] = { first: !joins(list[i - 1], list[i]), last: !joins(list[i], list[i + 1]) };
  }
  return result;
}

/**
 * Whether the sender's name goes above their group of messages. Not in a DM, nor in a chat named after the sender (a
 * bridged DM has the bridge bot in it, so it isn't marked direct): the avatar beside the group's last message says who
 * it is (omnia-android's `omniaIsNamedAfterSender`; the core has already cleaned both names of their network suffix).
 */
export function showsSenderName(room: { name: string; isDm: boolean } | null | undefined, senderName: string): boolean {
  if (room?.isDm) return false;
  const chat = room?.name.trim().toLowerCase();
  return !(chat && chat === senderName.trim().toLowerCase());
}

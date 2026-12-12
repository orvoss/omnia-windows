// "Find chats to merge" (omnia-android's `OmniaMergeReview*`): chats on different networks that look like one person,
// with tick boxes, Merge (one account data write) and "Not the same" (kept on this computer only). The grouping is the
// core's (`core/src/omnia/merge_review.rs`).

import type { MergeGroup } from "./core";

const KEY = "omnia.mergeReview.skipped";

/** The groups the user said aren't the same person, by `MergeGroup.key`. */
export function readSkipped(): string[] {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((k): k is string => typeof k === "string") : [];
  } catch {
    return [];
  }
}

/** Remembers that a group isn't the same person (until another chat joins it, which gives it another key). */
export function addSkipped(key: string): string[] {
  const skipped = [...new Set([...readSkipped(), key])];
  try {
    localStorage.setItem(KEY, JSON.stringify(skipped));
  } catch {
    // Not remembered: the group shows again next time.
  }
  return skipped;
}

/** The main rooms of a group's chats that are still ticked, which Merge joins into the first one's chat. */
export function roomsToMerge(group: MergeGroup, unticked: ReadonlySet<string>): string[] {
  return group.chats.map((c) => c.roomIds[0]).filter((id) => !unticked.has(id));
}

/** Whether Merge does anything: at least two chats are ticked. */
export function canMerge(group: MergeGroup, unticked: ReadonlySet<string>): boolean {
  return roomsToMerge(group, unticked).length >= 2;
}

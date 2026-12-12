// Timed mutes (omnia-android's `OmniaMuteDuration` and `formatOmniaMuteEnd`): the chat menu's Mute lasts an hour, 8
// hours, a week or for good. The end of a timed one is in account data `muted_until` (read here from the synced
// settings); the core ends it when it's due.

import type { ChatRow, MuteDuration } from "./core";
import { session } from "./session";

/** What the menu offers, in order. */
export const MUTE_DURATIONS: { duration: MuteDuration; label: string }[] = [
  { duration: "oneHour", label: "For 1 hour" },
  { duration: "eightHours", label: "For 8 hours" },
  { duration: "oneWeek", label: "For 1 week" },
  { duration: "always", label: "Always" },
];

/** When the chat's timed mute ends (the latest of its rooms'), or null if it isn't muted for a while. */
export function mutedUntil(row: Pick<ChatRow, "roomId" | "mergedRoomIds" | "muted">): number | null {
  if (!row.muted) return null;
  const rooms = (session.settings.muted_until as { rooms?: Record<string, number> } | undefined)?.rooms ?? {};
  const ends = [row.roomId, ...row.mergedRoomIds].flatMap((id) => (typeof rooms[id] === "number" ? [rooms[id]] : []));
  return ends.length > 0 ? Math.max(...ends) : null;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** When a timed mute ends: just the time if it's today, else the date too ("18:30", "19/10/26, 15:00"). */
export function formatMuteEnd(until: number, now = Date.now()): string {
  const end = new Date(until);
  const time = `${pad(end.getHours())}:${pad(end.getMinutes())}`;
  const today = new Date(now);
  const sameDay = end.getFullYear() === today.getFullYear() && end.getMonth() === today.getMonth() && end.getDate() === today.getDate();
  return sameDay ? time : `${pad(end.getDate())}/${pad(end.getMonth() + 1)}/${pad(end.getFullYear() % 100)}, ${time}`;
}

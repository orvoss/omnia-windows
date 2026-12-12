// What the chat's details pane works out from data it has: the members to show, the chat's shared media and polls, and
// the pinned banner's turn. Kept apart from the components so it can be tested.

import type { EventEntry, MemberInfo, NotificationMode, TimelineEntry } from "./core";

export const NOTIFICATION_LABELS: Record<NotificationMode, string> = {
  default: "Default",
  all: "All messages",
  mentions: "Mentions and keywords",
  mute: "Mute",
};

export const NOTIFICATION_MODES: NotificationMode[] = ["default", "all", "mentions", "mute"];

/** The role shown next to a member, if they have one. */
export function roleLabel(member: Pick<MemberInfo, "role" | "bridgeBot" | "invited">): string | null {
  if (member.bridgeBot) return "Bridge bot";
  if (member.invited) return "Invited";
  if (member.role === "admin") return "Admin";
  if (member.role === "moderator") return "Moderator";
  return null;
}

/** The members whose name or user id contains `query` (case doesn't matter), in the core's order. */
export function searchMembers(members: readonly MemberInfo[], query: string): MemberInfo[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...members];
  return members.filter((m) => m.name.toLowerCase().includes(q) || m.userId.toLowerCase().includes(q));
}

function events(timeline: readonly TimelineEntry[]): EventEntry[] {
  return timeline.filter((e): e is EventEntry => e.kind === "event");
}

export type SharedKind = "media" | "files";

/** The loaded timeline's photos and videos (`media`) or files (`files`), newest first. */
export function sharedMedia(timeline: readonly TimelineEntry[], kind: SharedKind): EventEntry[] {
  const wanted = kind === "media" ? ["image", "video"] : ["file", "audio"];
  return events(timeline)
    .filter((e) => wanted.includes(e.content.type) && !(e.content.type === "audio" && e.content.voice))
    .reverse();
}

/** The loaded timeline's polls, running ones first, each group newest first. */
export function pollsOf(timeline: readonly TimelineEntry[]): EventEntry[] {
  const polls = events(timeline).filter((e) => e.content.type === "poll").reverse();
  const ended = (e: EventEntry) => e.content.type === "poll" && e.content.ended;
  return [...polls.filter((p) => !ended(p)), ...polls.filter(ended)];
}

/**
 * The pinned banner shows the latest pin first; clicking jumps to the one shown and moves the banner to the next
 * older, round to the newest again. `shown` is the index into the pins (oldest first, as the core sends them).
 */
export function nextBanner(shown: number, count: number): number {
  if (count <= 0) return 0;
  return shown <= 0 ? count - 1 : shown - 1;
}

/** Keeps the banner's index inside the list after pins come or go (a new list starts at the latest). */
export function clampBanner(shown: number, count: number, grew: boolean): number {
  if (count <= 0) return 0;
  if (grew) return count - 1;
  return Math.min(shown, count - 1);
}

/** "Pinned message 2 of 3". */
export function bannerTitle(shown: number, count: number): string {
  return count > 1 ? `Pinned message ${shown + 1} of ${count}` : "Pinned message";
}

/** "1 member", "12 members". */
export function memberCountText(count: number): string {
  return `${count} ${count === 1 ? "member" : "members"}`;
}

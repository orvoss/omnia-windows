// Albums: bridges (Telegram's above all) send an album as one message per photo or video, with nothing linking them.
// Photos and videos sent together by the same sender are shown as one grid, like Telegram does. For Telegram messages
// omnia's server gives each one's real album (`TgExtras.album`); otherwise albums are guessed. Port of omnia-android's
// `OmniaAlbums`.

import type { EventEntry, Reaction, TimelineEntry } from "./core";
import { withTelegramCounts, type ExtrasMap } from "./telegram";

/** Longest gap between two items of an album. Bridges send an album's items within a second or two. */
export const ALBUM_MAX_GAP_MS = 5_000;
/** Telegram's album limit. */
export const ALBUM_MAX_ITEMS = 10;

/** A message that can be part of an album: a photo (not an animated one) or video that was sent, outside a thread. */
function canJoin(e: TimelineEntry): e is EventEntry {
  if (e.kind !== "event" || !e.eventId || e.inThread || e.sendState === "failed") return false;
  if (e.content.type === "video") return true;
  return e.content.type === "image" && e.content.media.mime !== "image/gif";
}

function caption(e: EventEntry): string | null {
  const c = e.content;
  return (c.type === "image" || c.type === "video" ? c.caption : null) || null;
}

/**
 * Joins runs of photos and videos from the same sender into one entry whose content is `{ type: "album" }`. The album
 * keeps its oldest item's id (so it stays put as items arrive, and the menu, replies and reactions go to that item) and
 * its newest item's time; its reactions are all the items' together. Two messages whose extras are both known are joined
 * only if Telegram put them in the same album. `entries` are oldest first.
 */
export function withAlbums(entries: readonly TimelineEntry[], extras: ExtrasMap = {}): TimelineEntry[] {
  const result: TimelineEntry[] = [];
  let run: EventEntry[] = [];

  const flush = () => {
    if (run.length < 2) result.push(...run);
    else result.push(albumOf(run));
    run = [];
  };

  for (const entry of entries) {
    if (!canJoin(entry)) {
      flush();
      result.push(entry);
      continue;
    }
    const previous = run[run.length - 1];
    if (previous && !joins(previous, entry, run, extras)) flush();
    run.push(entry);
  }
  flush();
  return result;
}

function joins(previous: EventEntry, entry: EventEntry, run: readonly EventEntry[], extras: ExtrasMap): boolean {
  if (run.length >= ALBUM_MAX_ITEMS) return false;
  const before = extras[previous.eventId!];
  const after = extras[entry.eventId!];
  if (before && after) return before.album !== null && before.album === after.album;
  return (
    previous.sender === entry.sender &&
    entry.timestamp - previous.timestamp >= 0 &&
    entry.timestamp - previous.timestamp <= ALBUM_MAX_GAP_MS &&
    // Only the album's oldest item may be a reply (Telegram puts it there).
    entry.replyTo === null &&
    // At most one caption.
    (caption(entry) === null || run.every((e) => caption(e) === null))
  );
}

/** `items` oldest first. */
function albumOf(items: EventEntry[]): EventEntry {
  const oldest = items[0];
  const newest = items[items.length - 1];
  const captioned = items.find((e) => caption(e) !== null);
  const text = captioned ? caption(captioned) : null;
  return {
    ...oldest,
    content: { type: "album", items, caption: text, captionHtml: captioned?.content.type === "image" || captioned?.content.type === "video" ? captioned.content.captionHtml : null },
    summary: text ?? "Album",
    timestamp: newest.timestamp,
    reactions: combinedReactions(items),
    edited: items.some((e) => e.edited),
    readBy: newest.readBy,
    delivery: items.some((e) => e.delivery === "failed") ? "failed" : newest.delivery,
    onlyEmoji: false,
    deleted: false,
    reel: null,
    call: null,
    shield: null,
  };
}

/** The items' reactions together: the same emoji adds up, but one person reacting to several photos counts once. */
function combinedReactions(items: readonly EventEntry[]): Reaction[] {
  const byKey = new Map<string, Reaction[]>();
  for (const r of items.flatMap((e) => e.reactions)) byKey.set(r.key, [...(byKey.get(r.key) ?? []), r]);
  return [...byKey.entries()]
    .map(([key, list]): Reaction => {
      const senders = [...new Set(list.flatMap((r) => r.senders))];
      // Telegram's counts have no senders: their counts are per photo, so the grid shows their sum.
      const known = list.every((r) => r.senders.length === r.count);
      return { key, count: known ? senders.length : list.reduce((n, r) => n + r.count, 0), own: list.some((r) => r.own), senders };
    })
    .sort((a, b) => b.count - a.count);
}

/**
 * The timeline as it is drawn: Telegram's reaction counts merged into each message, then albums. Entries it doesn't
 * change are returned as they are.
 */
export function timelineRows(entries: readonly TimelineEntry[], extras: ExtrasMap): TimelineEntry[] {
  const counted = entries.map((e) => {
    const counts = e.kind === "event" && e.eventId ? extras[e.eventId]?.reactions : undefined;
    if (!counts || counts.length === 0 || e.kind !== "event") return e;
    const reactions = withTelegramCounts(e.reactions, counts);
    return reactions === e.reactions ? e : { ...e, reactions: [...reactions] };
  });
  return withAlbums(counted, extras);
}

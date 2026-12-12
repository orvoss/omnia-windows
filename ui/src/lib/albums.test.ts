import { describe, expect, it } from "vitest";
import type { EventEntry, TimelineEntry } from "./core";
import { withAlbums, timelineRows } from "./albums";
import type { ExtrasMap, TgExtras } from "./telegram";

function entry(id: string, over: Partial<EventEntry> = {}): EventEntry {
  return {
    kind: "event", id, eventId: `$${id}`, sender: "@ana:x", senderName: "Ana", senderAvatar: null, own: false, timestamp: 0,
    content: { type: "text", body: "hi", html: null }, summary: "hi", replyTo: null, reactions: [], threadReplies: 0,
    inThread: false, edited: false, deleted: false, reel: null, call: null, shield: null, sendState: null, readBy: [], roomId: null, network: null, highlighted: false, onlyEmoji: false, ...over,
  };
}

const media = { key: "x/y", encrypted: false, mime: "image/jpeg", size: 1 };
function photo(n: number, at: number, caption: string | null = null, over: Partial<EventEntry> = {}): EventEntry {
  return entry(`photo${n}`, {
    timestamp: at,
    content: { type: "image", media, thumbnail: null, width: 10, height: 10, caption, captionHtml: null, filename: `${n}.jpg` },
    ...over,
  });
}

const names = (e: TimelineEntry) => (e as EventEntry).content.type === "album" ? ((e as EventEntry).content as { items: EventEntry[] }).items.map((i) => (i.content as { filename: string }).filename) : [];

const extras = (...albums: [number, string | null][]): ExtrasMap =>
  Object.fromEntries(albums.map(([n, album]): [string, TgExtras] => [`$photo${n}`, { album, buttons: [], link: null, reactions: [] }]));

describe("albums", () => {
  it("photos sent together become one album, oldest first, keeping the oldest's id", () => {
    const result = withAlbums([photo(1, 1_000), photo(2, 1_000), photo(3, 2_000)]);
    expect(result).toHaveLength(1);
    const album = result[0] as EventEntry;
    expect(album.eventId).toBe("$photo1");
    expect(album.timestamp).toBe(2_000);
    expect(names(album)).toEqual(["1.jpg", "2.jpg", "3.jpg"]);
  });

  it("videos join albums and the caption is kept", () => {
    const video = entry("video", { timestamp: 1_000, content: { type: "video", media, thumbnail: null, width: 1, height: 1, durationMs: 1, caption: null, captionHtml: null, filename: "v.mp4" } });
    const result = withAlbums([photo(1, 1_000, "Holiday"), video]);
    const album = result[0] as EventEntry;
    expect(album.content).toMatchObject({ type: "album", caption: "Holiday" });
    expect(names(album)).toHaveLength(2);
  });

  it("photos far apart, with two captions, or alone stay separate", () => {
    expect(withAlbums([photo(1, 0), photo(2, 60_000)])).toHaveLength(2);
    expect(withAlbums([photo(1, 0, "a"), photo(2, 0, "b")])).toHaveLength(2);
    const single = [photo(1, 0)];
    expect(withAlbums(single)).toEqual(single);
  });

  it("a text message between photos splits them", () => {
    expect(withAlbums([photo(1, 0), entry("text", { timestamp: 500 }), photo(2, 1_000)])).toHaveLength(3);
  });

  it("only the oldest photo of an album may be a reply, and other senders, threads and gifs don't join", () => {
    const reply = { eventId: "$o", senderName: "Ben", text: "x", own: false };
    expect(withAlbums([photo(1, 0, null, { replyTo: reply }), photo(2, 0)])).toHaveLength(1);
    expect(withAlbums([photo(1, 0), photo(2, 0, null, { replyTo: reply })])).toHaveLength(2);
    expect(withAlbums([photo(1, 0), photo(2, 0, null, { sender: "@ben:x" })])).toHaveLength(2);
    expect(withAlbums([photo(1, 0), photo(2, 0, null, { inThread: true })])).toHaveLength(2);
    const gif = photo(2, 0);
    if (gif.content.type === "image") gif.content.media = { ...media, mime: "image/gif" };
    expect(withAlbums([photo(1, 0), gif])).toHaveLength(2);
  });

  it("an album stops at ten items", () => {
    const eleven = Array.from({ length: 11 }, (_, i) => photo(i, 0));
    const result = withAlbums(eleven);
    expect(result).toHaveLength(2);
    expect(names(result[0])).toHaveLength(10);
  });

  it("Telegram's own albums are used when known", () => {
    // Sent together, but Telegram says 3 is in another album and 1 in none.
    const items = [photo(1, 0), photo(2, 0), photo(3, 1_000), photo(4, 1_000)];
    const result = withAlbums(items, extras([1, null], [2, null], [3, "b"], [4, "b"]));
    expect(result).toHaveLength(3);
    expect(names(result[2])).toEqual(["3.jpg", "4.jpg"]);
  });

  it("a Telegram album is joined even with a long gap and two captions", () => {
    const items = [photo(1, 0, "a"), photo(2, 60_000, "b")];
    expect(withAlbums(items, extras([1, "x"], [2, "x"]))).toHaveLength(1);
  });

  it("an album's reactions are all its items' together", () => {
    const a = photo(1, 0, null, { reactions: [{ key: "👍", count: 1, own: true, senders: ["Me"] }] });
    const b = photo(2, 0, null, { reactions: [{ key: "👍", count: 2, own: false, senders: ["Me", "Ben"] }, { key: "😂", count: 1, own: false, senders: ["Cy"] }] });
    const album = withAlbums([a, b])[0] as EventEntry;
    expect(album.reactions).toEqual([
      { key: "👍", count: 2, own: true, senders: ["Me", "Ben"] },
      { key: "😂", count: 1, own: false, senders: ["Cy"] },
    ]);
  });

  it("timelineRows merges Telegram's reaction counts before joining albums", () => {
    const a = photo(1, 0);
    const b = photo(2, 0);
    const map: ExtrasMap = {
      $photo1: { album: "x", buttons: [], link: null, reactions: [["👍", 3]] },
      $photo2: { album: "x", buttons: [], link: null, reactions: [["👍", 4]] },
    };
    const album = timelineRows([a, b], map)[0] as EventEntry;
    expect(album.reactions).toEqual([{ key: "👍", count: 7, own: false, senders: [] }]);
  });
});

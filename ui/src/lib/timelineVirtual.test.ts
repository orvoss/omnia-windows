import { describe, expect, it } from "vitest";
import type { EventEntry, TimelineEntry } from "./core";
import { positions } from "./groups";
import {
  STICK_TO_BOTTOM_PX,
  estimatePrependedHeight,
  estimateTimelineRowHeight,
  findEventRowIndex,
  isNearBottom,
  prependedRowCount,
  scrollDistances,
} from "./timelineVirtual";

function event(id: string, overrides: Partial<EventEntry> = {}): EventEntry {
  return {
    kind: "event",
    id,
    eventId: id,
    sender: "@alice:x",
    senderName: "Alice",
    senderAvatar: null,
    own: false,
    timestamp: 1000,
    content: { type: "text", body: "hello", html: null },
    summary: "hello",
    replyTo: null,
    reactions: [],
    threadReplies: 0,
    inThread: false,
    edited: false,
    sendState: null,
    readBy: [],
    roomId: "!r:x",
    network: null,
    highlighted: false,
    onlyEmoji: false,
    deleted: false,
    reel: null,
    call: null,
    shield: null,
    ...overrides,
  };
}

describe("estimateTimelineRowHeight", () => {
  it("estimates compact sizes for dividers, markers, and info lines", () => {
    expect(estimateTimelineRowHeight({ kind: "dayDivider", id: "d1", timestamp: 0 })).toBe(44);
    expect(estimateTimelineRowHeight({ kind: "dayDivider", id: "d2", timestamp: 0, timeGap: true })).toBe(32);
    expect(estimateTimelineRowHeight({ kind: "timelineStart", id: "s" })).toBe(34);
    expect(estimateTimelineRowHeight({ kind: "readMarker", id: "m" })).toBe(28);
    expect(estimateTimelineRowHeight(event("i", { content: { type: "info", text: "joined" } }))).toBe(32);
  });

  it("accounts for media, polls, replies, reactions, and first-in-group spacing", () => {
    const plain = estimateTimelineRowHeight(event("e1", { own: true }), { first: false, last: true });
    const firstIncoming = estimateTimelineRowHeight(event("e2", { own: false }), { first: true, last: true });
    expect(firstIncoming).toBeGreaterThan(plain);

    const photo = estimateTimelineRowHeight(
      event("img", {
        content: {
          type: "image",
          media: { key: "k", encrypted: false, mime: "image/jpeg", size: 100 },
          thumbnail: null,
          width: 800,
          height: 600,
          caption: "Nice sunset",
          captionHtml: null,
          filename: "a.jpg",
        },
        reactions: [{ key: "❤️", count: 1, own: false, senders: ["@a:x"] }],
      }),
    );
    expect(photo).toBeGreaterThan(280);

    const poll = estimateTimelineRowHeight(
      event("p", {
        content: {
          type: "poll",
          question: "Lunch?",
          disclosed: true,
          maxSelections: 1,
          answers: [
            { id: "1", text: "A", votes: 0, own: false },
            { id: "2", text: "B", votes: 0, own: false },
            { id: "3", text: "C", votes: 0, own: false },
          ],
          ended: false,
          totalVotes: 0,
        },
      }),
    );
    expect(poll).toBeGreaterThan(200);
  });
});

describe("scrollDistances and isNearBottom", () => {
  it("computes clamped distances from top and bottom", () => {
    expect(scrollDistances(0, 2000, 600)).toEqual({ fromTop: 0, fromBottom: 1400 });
    expect(scrollDistances(1400, 2000, 600)).toEqual({ fromTop: 1400, fromBottom: 0 });
    expect(scrollDistances(-5, 400, 600)).toEqual({ fromTop: 0, fromBottom: 0 });
  });

  it("detects when the scroller is within the stick-to-bottom threshold", () => {
    expect(isNearBottom(1400, 2000, 600)).toBe(true);
    expect(isNearBottom(1400 - STICK_TO_BOTTOM_PX, 2000, 600)).toBe(true);
    expect(isNearBottom(1400 - STICK_TO_BOTTOM_PX - 1, 2000, 600)).toBe(false);
    // Short timeline that fits completely in the viewport is always near bottom.
    expect(isNearBottom(0, 300, 600)).toBe(true);
  });
});

describe("prependedRowCount and estimatePrependedHeight", () => {
  it("detects prepended rows and ignores appends or resets", () => {
    expect(prependedRowCount([], ["a", "b"])).toBe(0);
    expect(prependedRowCount(["a", "b"], ["a", "b", "c"])).toBe(0);
    expect(prependedRowCount(["a", "b"], ["x", "y", "a", "b"])).toBe(2);
    expect(prependedRowCount(["a", "b"], ["x", "y", "z"])).toBe(0);
    expect(prependedRowCount(["a", "b", "c"], ["b", "c"])).toBe(0);
  });

  it("sums estimated heights for prepended rows", () => {
    const rows: TimelineEntry[] = [
      { kind: "dayDivider", id: "d1", timestamp: 0 },
      event("e1"),
      event("e2"),
    ];
    const pos = positions(rows);
    expect(estimatePrependedHeight(rows, pos, 2)).toBe(
      estimateTimelineRowHeight(rows[0], pos[0]) + estimateTimelineRowHeight(rows[1], pos[1]),
    );
  });
});

describe("findEventRowIndex", () => {
  it("finds direct events and events nested inside albums", () => {
    const photo1 = event("$p1");
    const photo2 = event("$p2");
    const album = event("$p1", {
      content: { type: "album", items: [photo1, photo2], caption: null, captionHtml: null },
    });
    const rows: TimelineEntry[] = [
      { kind: "dayDivider", id: "d1", timestamp: 0 },
      event("$e1"),
      album,
      event("$e3"),
    ];
    expect(findEventRowIndex(rows, "$e1")).toBe(1);
    expect(findEventRowIndex(rows, "$p1")).toBe(2);
    expect(findEventRowIndex(rows, "$p2")).toBe(2);
    expect(findEventRowIndex(rows, "$e3")).toBe(3);
    expect(findEventRowIndex(rows, "$missing")).toBe(-1);
  });
});

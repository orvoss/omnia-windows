import { describe, expect, it } from "vitest";
import type { EventEntry, TimelineEntry } from "./core";
import { GROUP_GAP_MS, position, positions, showsSenderName } from "./groups";

function msg(id: string, sender: string, timestamp: number, info = false): EventEntry {
  return {
    kind: "event",
    id,
    eventId: id,
    sender,
    senderName: sender,
    senderAvatar: null,
    own: false,
    timestamp,
    content: info ? { type: "info", text: id } : { type: "text", body: id, html: null },
    summary: id,
    replyTo: null,
    reactions: [],
    threadReplies: 0,
    inThread: false,
    edited: false,
    sendState: null,
    readBy: [],
    roomId: null,
    network: null,
    highlighted: false,
    onlyEmoji: false,
    deleted: false,
    reel: null,
    call: null,
    shield: null,
  };
}

describe("position", () => {
  it("groups a sender's messages until someone else, a gap, or a divider", () => {
    const list: TimelineEntry[] = [
      msg("a", "@x", 0),
      msg("b", "@x", 1000),
      msg("c", "@y", 2000),
      msg("d", "@y", 2000 + GROUP_GAP_MS + 1),
      { kind: "dayDivider", id: "day", timestamp: 0 },
      msg("e", "@y", 2000 + GROUP_GAP_MS + 2),
      msg("f", "@y", 2000 + GROUP_GAP_MS + 3, true),
    ];
    expect(list.map((_, i) => position(list, i))).toEqual([
      { first: true, last: false },
      { first: false, last: true },
      { first: true, last: true },
      { first: true, last: true },
      { first: true, last: true },
      { first: true, last: true },
      { first: true, last: true },
    ]);
    expect(positions(list)).toEqual(list.map((_, i) => position(list, i)));
  });

  it("returns an empty array for an empty timeline", () => {
    expect(positions([])).toEqual([]);
  });
});

describe("showsSenderName", () => {
  it("names the sender in a group", () => {
    expect(showsSenderName({ name: "Book club", isDm: false }, "Sam")).toBe(true);
  });
  it("does not name the sender in a DM", () => {
    expect(showsSenderName({ name: "Sam", isDm: true }, "Sam")).toBe(false);
  });
  it("does not name the sender in a bridged DM that is not marked direct but is named after them", () => {
    expect(showsSenderName({ name: "Sam Smith", isDm: false }, "sam smith ")).toBe(false);
  });
  it("names the sender when there is no chat yet", () => {
    expect(showsSenderName(null, "Sam")).toBe(true);
  });
});

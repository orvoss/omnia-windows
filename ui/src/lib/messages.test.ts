import { describe, expect, it } from "vitest";
import type { EventEntry, MessageActions } from "./core";
import {
  duration,
  fileSize,
  geoPoint,
  isOpenableLink,
  lastOwnEditable,
  linkify,
  mapLink,
  mediaBox,
  messageLink,
  showsDelivered,
  showsNotDelivered,
  messageMenu,
  quickReactions,
  typingText,
  waveformBars, mapTiles } from "./messages";

const none: MessageActions = {
  reply: false,
  thread: false,
  edit: false,
  remove: false,
  react: false,
  allowedReactions: null,
  copy: false,
  copyLink: false,
  endPoll: false,
  retry: false,
  cancel: false,
  viewSource: false,
  pin: false,
  unpin: false,
  forward: false,
  report: false, reportAd: false,
};

function event(over: Partial<EventEntry>): EventEntry {
  return {
    kind: "event",
    id: "x",
    eventId: "$x",
    sender: "@a:b",
    senderName: "A",
    senderAvatar: null,
    own: false,
    timestamp: 0,
    content: { type: "text", body: "hi", html: null },
    summary: "hi",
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
    ...over,
  };
}

describe("mediaBox", () => {
  it("keeps the picture's shape inside the box", () => {
    expect(mediaBox(640, 480)).toEqual({ width: 320, height: 240 });
    expect(mediaBox(1080, 1920)).toEqual({ width: 203, height: 360 });
    expect(mediaBox(100, 50)).toEqual({ width: 100, height: 60 });
  });
  it("is a square without sizes", () => {
    expect(mediaBox(null, 10)).toEqual({ width: 320, height: 320 });
  });
});

describe("formatting", () => {
  it("writes durations and sizes", () => {
    expect(duration(5_400)).toBe("0:05");
    expect(duration(65_000)).toBe("1:05");
    expect(duration(3_725_000)).toBe("1:02:05");
    expect(duration(null)).toBe("");
    expect(fileSize(512)).toBe("512 B");
    expect(fileSize(2048)).toBe("2 KB");
    expect(fileSize(3 * 1024 * 1024)).toBe("3 MB");
    expect(fileSize(1.5 * 1024 * 1024)).toBe("1.5 MB");
  });
  it("reads geo URIs", () => {
    expect(geoPoint("geo:-33.86,151.21;u=35")).toEqual({ lat: -33.86, lon: 151.21 });
    expect(geoPoint("geo:100,0")).toBeNull();
    expect(geoPoint("https://x")).toBeNull();
    expect(mapLink("geo:1,2")).toBe("https://www.openstreetmap.org/?mlat=1&mlon=2#map=16/1/2");
  });
  it("says who is typing", () => {
    expect(typingText([])).toBe("");
    expect(typingText(["Ana"])).toBe("Ana is typing");
    expect(typingText(["Ana", "Ben"])).toBe("Ana and Ben are typing");
    expect(typingText(["Ana", "Ben", "Cy"])).toBe("Ana, Ben and 1 other are typing");
    expect(typingText(["Ana", "Ben", "Cy", "Di"])).toBe("Ana, Ben and 2 others are typing");
  });
  it("links to a message", () => {
    expect(messageLink("!r:s", "$e")).toBe("https://matrix.to/#/!r%3As/%24e");
  });
});

describe("waveformBars", () => {
  it("takes each slice's peak, scaled to 0-1", () => {
    expect(waveformBars([0, 1024, 512, 256], 2)).toEqual([1, 0.5]);
  });
  it("draws flat bars without a waveform", () => {
    expect(waveformBars([], 3)).toEqual([0.3, 0.3, 0.3]);
  });
});

describe("the message menu", () => {
  it("offers only what the core allows, in the phone's order", () => {
    expect(messageMenu({ ...none, reply: true, edit: true, copy: true, remove: true, viewSource: true })).toEqual([
      "reply",
      "quote",
      "edit",
      "copy",
      "makeTask",
      "viewSource",
      "remove",
    ]);
    expect(messageMenu({ ...none, retry: true, cancel: true })).toEqual(["retry", "cancel"]);
    // A message still sending can't be cancelled from the menu (it's on its way).
    expect(messageMenu({ ...none, cancel: true })).toEqual([]);
  });
  it("offers Report as ad after Report", () => {
    expect(messageMenu({ ...none, report: true, reportAd: true, remove: true })).toEqual(["report", "reportAd", "remove"]);
  });
  it("limits the reactions pill to what the network takes", () => {
    expect(quickReactions(["👍", "❤️", "😂"], null)).toEqual(["👍", "❤️", "😂"]);
    expect(quickReactions(["👍", "❤️", "😂"], ["❤️", "👍"])).toEqual(["👍", "❤️"]);
  });
  it("finds the last message the user can edit", () => {
    const list = [
      event({ id: "1", own: true }),
      event({ id: "2", own: false }),
      event({ id: "3", own: true, content: { type: "deleted" } }),
      { kind: "dayDivider" },
    ];
    expect(lastOwnEditable(list)?.id).toBe("1");
    expect(lastOwnEditable([event({ own: true, eventId: null })])).toBeNull();
  });
});

describe("linkify", () => {
  it("finds links and leaves the sentence's punctuation out", () => {
    expect(linkify("see https://example.org/a. ok")).toEqual([
      { text: "see " },
      { text: "https://example.org/a", url: "https://example.org/a" },
      { text: ". ok" },
    ]);
    expect(linkify("(www.example.org)")).toEqual([
      { text: "(" },
      { text: "www.example.org", url: "https://www.example.org" },
      { text: ")" },
    ]);
    expect(linkify("https://en.wikipedia.org/wiki/Rust_(language)")[0].url).toBe("https://en.wikipedia.org/wiki/Rust_(language)");
    expect(linkify("no links")).toEqual([{ text: "no links" }]);
  });
  it("opens only web and mail links outside", () => {
    expect(isOpenableLink("https://x")).toBe(true);
    expect(isOpenableLink("mailto:a@b")).toBe(true);
    expect(isOpenableLink("javascript:alert(1)")).toBe(false);
    expect(isOpenableLink("file:///etc/passwd")).toBe(false);
  });
});

describe("map tiles", () => {
  it("cover the box around the point", () => {
    // Null Island at zoom 1: the point is the corner of four tiles, in the box's middle.
    const tiles = mapTiles(0, 0, 1, 100, 100);
    expect(tiles.map((t) => t.url).sort()).toEqual([
      "https://tile.openstreetmap.org/1/0/0.png",
      "https://tile.openstreetmap.org/1/0/1.png",
      "https://tile.openstreetmap.org/1/1/0.png",
      "https://tile.openstreetmap.org/1/1/1.png",
    ]);
    expect(tiles.find((t) => t.url.endsWith("/1/1/1.png"))).toMatchObject({ left: 50, top: 50 });
  });

  it("wrap round the date line and stop at the poles", () => {
    const tiles = mapTiles(0, 180, 1, 100, 100);
    expect(tiles.every((t) => /\/1\/[01]\/[01]\.png$/.test(t.url))).toBe(true);
    expect(mapTiles(85, 0, 1, 100, 400).every((t) => !t.url.includes("/-"))).toBe(true);
  });
});

describe("delivery marks", () => {
  it("show the filled check on a delivered message nobody has read", () => {
    expect(showsDelivered(event({ delivery: "delivered", sendState: null }))).toBe(true);
    expect(showsDelivered(event({ delivery: "delivered", sendState: "sent" }))).toBe(true);
    expect(showsDelivered(event({ delivery: "delivered", sendState: "sending" }))).toBe(false);
    expect(showsDelivered(event({ delivery: "delivered", readBy: [{ userId: "@a:b", name: "A", avatar: null }] }))).toBe(false);
    expect(showsDelivered(event({ delivery: null }))).toBe(false);
  });

  it("show the red mark on a refused message, unless it never left this computer", () => {
    expect(showsNotDelivered(event({ delivery: "failed", sendState: null }))).toBe(true);
    expect(showsNotDelivered(event({ delivery: "failed", sendState: "sent" }))).toBe(true);
    expect(showsNotDelivered(event({ delivery: "failed", sendState: "failed" }))).toBe(false);
    expect(showsNotDelivered(event({ delivery: "delivered" }))).toBe(false);
  });
});

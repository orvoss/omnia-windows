import { describe, expect, it } from "vitest";
import {
  commentMediaKind,
  footerLabel,
  formatDuration,
  isNearEnd,
  quoteText,
  sameSender,
  toggledReaction,
  uploadProblem,
  withCommentReaction,
} from "./comments";
import type { TgComment } from "./telegram";

const comment = (over: Partial<TgComment> = {}): TgComment => ({
  id: 1,
  sender: "Ana",
  text: "hi",
  timestamp: 0,
  links: [],
  media: null,
  link: null,
  senderPeer: "user:1",
  replyTo: null,
  hasThumb: false,
  reactions: [],
  duration: null,
  mime: null,
  size: null,
  fileName: null,
  chosen: [],
  ...over,
});

describe("reacting to a comment", () => {
  it("adds the user's reaction", () => {
    const c = withCommentReaction(comment({ reactions: [["👍", 2]] }), "🔥");
    expect(c.reactions).toEqual([["👍", 2], ["🔥", 1]]);
    expect(c.chosen).toEqual(["🔥"]);
  });

  it("replaces the user's earlier reaction, as Telegram allows one", () => {
    const c = withCommentReaction(comment({ reactions: [["👍", 1], ["❤️", 3]], chosen: ["👍"] }), "❤️");
    expect(c.reactions).toEqual([["❤️", 4]]);
    expect(c.chosen).toEqual(["❤️"]);
  });

  it("takes it back", () => {
    const c = withCommentReaction(comment({ reactions: [["👍", 2]], chosen: ["👍"] }), null);
    expect(c.reactions).toEqual([["👍", 1]]);
    expect(c.chosen).toEqual([]);
  });

  it("a tap on the user's own reaction takes it back", () => {
    expect(toggledReaction({ chosen: ["👍"] }, "👍")).toBeNull();
    expect(toggledReaction({ chosen: ["👍"] }, "🔥")).toBe("🔥");
  });
});

describe("comment bubbles", () => {
  it("the footer invites a first comment", () => {
    expect(footerLabel(0)).toBe("Leave a comment");
    expect(footerLabel(1)).toBe("1 comment");
    expect(footerLabel(12)).toBe("12 comments");
  });

  it("consecutive comments by one person are grouped", () => {
    expect(sameSender(comment(), comment({ id: 2 }))).toBe(true);
    expect(sameSender(comment(), comment({ senderPeer: "user:2" }))).toBe(false);
    expect(sameSender(comment(), undefined)).toBe(false);
  });

  it("media is drawn by kind", () => {
    expect(commentMediaKind({ media: "voice", hasThumb: false })).toBe("voice");
    expect(commentMediaKind({ media: "video", hasThumb: true })).toBe("video");
    expect(commentMediaKind({ media: "video", hasThumb: false })).toBe("file");
    expect(commentMediaKind({ media: "photo", hasThumb: true })).toBe("picture");
    expect(commentMediaKind({ media: "sticker", hasThumb: true })).toBe("picture");
    expect(commentMediaKind({ media: "photo", hasThumb: false })).toBe("label");
    expect(commentMediaKind({ media: "file", hasThumb: false })).toBe("file");
    expect(commentMediaKind({ media: null, hasThumb: false })).toBeNull();
  });

  it("a quote without text names its media", () => {
    expect(quoteText({ text: " ", media: "photo" })).toBe("📷 Photo");
    expect(quoteText({ text: "yes", media: "photo" })).toBe("yes");
  });

  it("durations read like a player's", () => {
    expect(formatDuration(42)).toBe("0:42");
    expect(formatDuration(725)).toBe("12:05");
  });

  it("new comments scroll into view only from the end of the list", () => {
    expect(isNearEnd({ scrollHeight: 1000, scrollTop: 600, clientHeight: 400 })).toBe(true);
    expect(isNearEnd({ scrollHeight: 1000, scrollTop: 100, clientHeight: 400 })).toBe(false);
  });

  it("files past the server's limit and long captions are refused", () => {
    expect(uploadProblem(10, "", 20, 5)).toBeNull();
    expect(uploadProblem(21, "", 20, 5)).toMatch(/20 MB/);
    expect(uploadProblem(10, "toolong", 20, 5)).toMatch(/5 characters/);
  });
});

import { describe, expect, it } from "vitest";
import type { EventEntry, MessageActions } from "./core";
import {
  availability,
  canBeSelected,
  copyTextOf,
  deleteTitle,
  extendMessageSelection,
  rangeIds,
  removableEntries,
  selectedMessages,
  selectedEntries,
  setMessageOrder,
  startSelectingMessages,
  stopSelectingMessages,
  toggleMessageSelected,
} from "./messageSelection";

function entry(id: string, over: Partial<EventEntry> = {}): EventEntry {
  return {
    kind: "event",
    id,
    eventId: `$${id}`,
    sender: "@ana:x",
    senderName: "Ana",
    senderAvatar: null,
    own: false,
    timestamp: Number(id) || 0,
    content: { type: "text", body: `text ${id}`, html: null },
    summary: "",
    replyTo: null,
    reactions: [],
    threadReplies: 0,
    inThread: false,
    edited: false,
    sendState: null,
    readBy: [],
    roomId: "!a:x",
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

const actions = (over: Partial<MessageActions> = {}): MessageActions => ({
  reply: true, thread: true, edit: false, remove: true, react: true, allowedReactions: null, copy: true, copyLink: true,
  endPoll: false, retry: false, cancel: false, viewSource: true, pin: true, unpin: false, forward: true, report: false, reportAd: false,
  ...over,
});

describe("selecting messages", () => {
  it("is for sent messages, not info lines, call cards, kept deleted copies or unsent ones", () => {
    expect(canBeSelected(entry("1"))).toBe(true);
    expect(canBeSelected(entry("1", { eventId: null, sendState: "sending" }))).toBe(false);
    expect(canBeSelected(entry("1", { sendState: "failed" }))).toBe(false);
    expect(canBeSelected(entry("1", { content: { type: "info", text: "Ana joined" } }))).toBe(false);
    expect(canBeSelected(entry("1", { content: { type: "deleted" } }))).toBe(false);
    expect(canBeSelected(entry("1", { deleted: true }))).toBe(false);
  });
  it("lists the selected messages oldest first, an album as its pictures", () => {
    const picture = (id: string) => entry(id, { content: { type: "image", media: {} as never, thumbnail: null, width: 1, height: 1, caption: null, captionHtml: null, filename: "a.jpg" } });
    const album = entry("5", { content: { type: "album", items: [picture("5"), picture("6")], caption: null, captionHtml: null } });
    const timeline = [entry("9"), album, entry("2"), entry("3")];
    expect(selectedEntries(timeline, ["9", "2", "5"]).map((e) => e.id)).toEqual(["2", "5", "6", "9"]);
    expect(selectedEntries(timeline, [])).toEqual([]);
  });
});

describe("copying the selection", () => {
  it("is one line per message with text, with no names from one sender", () => {
    expect(copyTextOf([entry("1"), entry("2")])).toBe("text 1\ntext 2");
  });
  it("starts each line with the sender when there are several", () => {
    expect(copyTextOf([entry("1"), entry("2", { sender: "@bo:x", senderName: "Bo" })])).toBe("Ana: text 1\nBo: text 2");
  });
  it("uses a picture's caption and skips what has no text", () => {
    const photo = (caption: string | null) =>
      entry("3", { content: { type: "image", media: {} as never, thumbnail: null, width: 1, height: 1, caption, captionHtml: null, filename: "a.jpg" } });
    expect(copyTextOf([entry("1"), photo("Look"), photo(null)])).toBe("text 1\nLook");
  });
});

describe("what the selection allows", () => {
  const two = [entry("1"), entry("2")];
  it("copies when any has text, forwards only when every message can, deletes when any can be removed", () => {
    expect(availability(two, [actions(), actions()])).toEqual({ canCopy: true, canForward: true, canDelete: true });
    expect(availability(two, [actions(), actions({ remove: false })]).canDelete).toBe(true);
    expect(availability(two, [actions({ remove: false }), actions({ remove: false })]).canDelete).toBe(false);
    expect(availability(two, [actions({ forward: false }), actions()]).canForward).toBe(false);
  });
  it("allows nothing for no messages or until every message's actions are known", () => {
    expect(availability([], [])).toEqual({ canCopy: false, canForward: false, canDelete: false });
    expect(availability(two, [actions()]).canDelete).toBe(false);
  });
  it("asks for the right number", () => {
    expect(deleteTitle(1)).toBe("Delete this message?");
    expect(deleteTitle(3)).toBe("Delete 3 messages?");
    expect(deleteTitle(1, 1)).toBe("Delete this message?");
    expect(deleteTitle(3, 3)).toBe("Delete 3 messages?");
  });
  it("says how many of the selection are deleted when only some can be", () => {
    expect(deleteTitle(1, 3)).toBe("Delete 1 of 3 messages?");
    expect(deleteTitle(2, 5)).toBe("Delete 2 of 5 messages?");
  });
});

describe("the messages Delete removes", () => {
  const three = [entry("1"), entry("2"), entry("3")];
  it("is only the ones that can be removed, in order", () => {
    expect(removableEntries(three, [actions(), actions({ remove: false }), actions()]).map((e) => e.id)).toEqual(["1", "3"]);
  });
  it("is all of them when all can be, none when none can", () => {
    expect(removableEntries(three, [actions(), actions(), actions()])).toEqual(three);
    expect(removableEntries(three, [actions({ remove: false }), actions({ remove: false }), actions({ remove: false })])).toEqual([]);
  });
  it("is none until every message's actions are known", () => {
    expect(removableEntries(three, [actions()])).toEqual([]);
    expect(removableEntries([], [])).toEqual([]);
  });
});

describe("Shift+click range", () => {
  const info = entry("3", { content: { type: "info", text: "Ana joined" } });
  const timeline = [entry("1"), entry("2"), { kind: "dayDivider", timestamp: 0 } as never, info, entry("4", { deleted: true }), entry("5"), entry("6")];
  it("is the selectable messages between two, either way round, in timeline order", () => {
    expect(rangeIds(timeline, "1", "5")).toEqual(["1", "2", "5"]);
    expect(rangeIds(timeline, "6", "2")).toEqual(["2", "5", "6"]);
  });
  it("is just the message with no start, or one that left the timeline", () => {
    expect(rangeIds(timeline, null, "5")).toEqual(["5"]);
    expect(rangeIds(timeline, "99", "5")).toEqual(["5"]);
    expect(rangeIds(timeline, "1", "99")).toEqual([]);
  });
  it("extends from the last clicked message and keeps what was picked", () => {
    setMessageOrder(() => timeline);
    startSelectingMessages(timeline[0] as never);
    extendMessageSelection(timeline[5] as never);
    expect(selectedMessages()).toEqual(["1", "2", "5"]);
    // The next range starts at the one clicked last (5), not the first.
    extendMessageSelection(timeline[6] as never);
    expect(selectedMessages()).toEqual(["1", "2", "5", "6"]);
    toggleMessageSelected(timeline[1] as never);
    expect(selectedMessages()).toEqual(["1", "5", "6"]);
    // The anchor is now 2 (clicked last): the range 2 to 1 adds 2 again.
    extendMessageSelection(timeline[0] as never);
    expect(selectedMessages()).toEqual(["1", "5", "6", "2"]);
    stopSelectingMessages();
    expect(selectedMessages()).toEqual([]);
  });
  it("starts a selection with a Shift+click when there is none", () => {
    setMessageOrder(() => timeline);
    stopSelectingMessages();
    extendMessageSelection(timeline[1] as never);
    expect(selectedMessages()).toEqual(["2"]);
    stopSelectingMessages();
  });
  it("ignores a message that can't be selected", () => {
    setMessageOrder(() => timeline);
    stopSelectingMessages();
    extendMessageSelection(info);
    expect(selectedMessages()).toEqual([]);
  });
});

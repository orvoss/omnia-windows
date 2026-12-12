import { describe, expect, it } from "vitest";
import type { EventEntry, MemberInfo, MessageActions, TimelineEntry } from "./core";
import { bannerTitle, clampBanner, memberCountText, nextBanner, pollsOf, roleLabel, searchMembers, sharedMedia } from "./details";
import { MENU_LABELS, messageMenu } from "./messages";

const member = (over: Partial<MemberInfo>): MemberInfo => ({
  userId: "@a:b",
  name: "Ana Souza",
  avatar: null,
  role: "member",
  powerLevel: 0,
  bridgeBot: false,
  invited: false,
  ...over,
});

function event(id: string, content: EventEntry["content"]): EventEntry {
  return {
    kind: "event",
    id,
    eventId: `$${id}`,
    sender: "@a:b",
    senderName: "Ana",
    senderAvatar: null,
    own: false,
    timestamp: 0,
    content,
    summary: "",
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
const media = { key: "s/a", encrypted: false, mime: null, size: null };
const poll = (ended: boolean): EventEntry["content"] => ({ type: "poll", question: "?", disclosed: true, maxSelections: 1, answers: [], ended, totalVotes: 0 });

describe("members", () => {
  it("are found by name or user id", () => {
    const list = [member({}), member({ userId: "@ben:b", name: "Ben" })];
    expect(searchMembers(list, "ana").map((m) => m.name)).toEqual(["Ana Souza"]);
    expect(searchMembers(list, "@ben").map((m) => m.name)).toEqual(["Ben"]);
    expect(searchMembers(list, "  ")).toHaveLength(2);
  });
  it("show a role, bots and invites first", () => {
    expect(roleLabel(member({ role: "admin" }))).toBe("Admin");
    expect(roleLabel(member({ role: "moderator" }))).toBe("Moderator");
    expect(roleLabel(member({}))).toBeNull();
    expect(roleLabel(member({ bridgeBot: true, role: "admin" }))).toBe("Bridge bot");
    expect(roleLabel(member({ invited: true }))).toBe("Invited");
    expect(memberCountText(1)).toBe("1 member");
    expect(memberCountText(3)).toBe("3 members");
  });
});

describe("shared media and polls", () => {
  const timeline: TimelineEntry[] = [
    { kind: "dayDivider", id: "d", timestamp: 0 },
    event("1", { type: "image", media, thumbnail: null, width: null, height: null, caption: null, captionHtml: null, filename: "a.jpg" }),
    event("2", { type: "file", media, caption: null, captionHtml: null, filename: "a.pdf" }),
    event("3", { type: "audio", media, durationMs: 1, voice: true, waveform: [], caption: null, filename: "v.ogg" }),
    event("4", { type: "video", media, thumbnail: null, width: null, height: null, durationMs: null, caption: null, captionHtml: null, filename: "a.mp4" }),
    event("5", poll(true)),
    event("6", poll(false)),
  ];
  it("lists photos and videos, then files, newest first, without voice messages", () => {
    expect(sharedMedia(timeline, "media").map((e) => e.id)).toEqual(["4", "1"]);
    expect(sharedMedia(timeline, "files").map((e) => e.id)).toEqual(["2"]);
  });
  it("puts running polls before ended ones", () => {
    expect(pollsOf(timeline).map((e) => e.id)).toEqual(["6", "5"]);
  });
});

describe("the pinned banner", () => {
  it("starts at the latest pin and cycles to older ones and round", () => {
    expect(nextBanner(2, 3)).toBe(1);
    expect(nextBanner(1, 3)).toBe(0);
    expect(nextBanner(0, 3)).toBe(2);
    expect(nextBanner(0, 0)).toBe(0);
  });
  it("stays inside the list as pins change", () => {
    expect(clampBanner(0, 3, true)).toBe(2);
    expect(clampBanner(2, 2, false)).toBe(1);
    expect(clampBanner(5, 0, false)).toBe(0);
    expect(bannerTitle(1, 3)).toBe("Pinned message 2 of 3");
    expect(bannerTitle(0, 1)).toBe("Pinned message");
  });
});

describe("pinning in the message menu", () => {
  const none: MessageActions = {
    reply: false, thread: false, edit: false, remove: false, react: false, allowedReactions: null, copy: false, copyLink: false,
    endPoll: false, retry: false, cancel: false, viewSource: false, pin: false, unpin: false, forward: false, report: false, reportAd: false,
  };
  it("offers Pin or Unpin", () => {
    expect(messageMenu({ ...none, pin: true })).toEqual(["pin"]);
    expect(messageMenu({ ...none, unpin: true })).toEqual(["unpin"]);
    expect(MENU_LABELS.pin).toBe("Pin");
    expect(MENU_LABELS.unpin).toBe("Unpin");
  });
});

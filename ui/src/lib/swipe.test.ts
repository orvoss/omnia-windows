import { describe, expect, it } from "vitest";
import { COOLDOWN_MS, MAX_OFFSET, THRESHOLD, canSwipe, cooldownMs, offsetAfterWheel, swipeAction, swipeAt, swipeLabel } from "./swipe";

const wheel = (deltaX: number, deltaY = 0, extra = {}) => ({ deltaX, deltaY, deltaMode: 0, shiftKey: false, ...extra });
const chat = { roomId: "!a:x", mergedRoomIds: ["!b:x"], unread: 0, mentions: 0, notifications: 0, markedUnread: false, archived: false };

describe("swiping a chat", () => {
  it("drags the row the way the fingers go: natural scrolling makes a right swipe a negative deltaX", () => {
    expect(offsetAfterWheel(0, wheel(-30))).toBe(30);
    expect(offsetAfterWheel(30, wheel(-30))).toBe(60);
    expect(offsetAfterWheel(0, wheel(40))).toBe(-40);
  });
  it("never drags past the limit", () => {
    expect(offsetAfterWheel(MAX_OFFSET - 5, wheel(-50))).toBe(MAX_OFFSET);
    expect(offsetAfterWheel(-MAX_OFFSET + 5, wheel(50))).toBe(-MAX_OFFSET);
  });
  it("leaves vertical scrolling alone", () => {
    expect(offsetAfterWheel(0, wheel(0, 40))).toBeNull();
    expect(offsetAfterWheel(0, wheel(5, 40))).toBeNull();
    // A swipe that isn't clearly sideways doesn't start...
    expect(offsetAfterWheel(0, wheel(-10, 8))).toBeNull();
    // ...but one under way carries on through a little drift.
    expect(offsetAfterWheel(40, wheel(-10, 8))).toBe(50);
  });
  it("is not a mouse wheel's steps or Shift+wheel", () => {
    expect(offsetAfterWheel(0, wheel(-3, 0, { deltaMode: 1 }))).toBeNull();
    expect(offsetAfterWheel(0, wheel(-100, 0, { shiftKey: true }))).toBeNull();
  });
  it("runs an action only past the threshold: right reads, left archives", () => {
    expect(swipeAt(THRESHOLD - 1)).toBeNull();
    expect(swipeAt(-(THRESHOLD - 1))).toBeNull();
    expect(swipeAt(THRESHOLD)).toBe("toggleRead");
    expect(swipeAt(-THRESHOLD)).toBe("toggleArchive");
  });
  it("marks an unread chat read and a read chat unread", () => {
    expect(swipeAction("toggleRead", { ...chat, unread: 2 })).toEqual({ kind: "read", rooms: ["!a:x", "!b:x"], read: true });
    expect(swipeAction("toggleRead", chat)).toEqual({ kind: "read", rooms: ["!a:x", "!b:x"], read: false });
    expect(swipeLabel("toggleRead", { ...chat, markedUnread: true })).toBe("Mark as read");
    expect(swipeLabel("toggleRead", chat)).toBe("Mark as unread");
  });
  it("archives a chat and unarchives one in the archive", () => {
    expect(swipeAction("toggleArchive", chat)).toEqual({ kind: "archive", room: "!a:x", archived: true });
    expect(swipeAction("toggleArchive", { ...chat, archived: true })).toEqual({ kind: "archive", room: "!a:x", archived: false });
    expect(swipeLabel("toggleArchive", { ...chat, archived: true })).toBe("Unarchive");
  });
  it("is for chats, not folders or invites", () => {
    expect(canSwipe({ folder: null, invited: false })).toBe(true);
    expect(canSwipe({ folder: { id: "f", chatCount: 2, chats: [] }, invited: false })).toBe(false);
    expect(canSwipe({ folder: null, invited: true })).toBe(false);
  });
  it("waits longer for a Mac trackpad's momentum to end", () => {
    expect(cooldownMs(false)).toBe(COOLDOWN_MS);
    expect(cooldownMs(true)).toBeGreaterThan(COOLDOWN_MS);
    expect(cooldownMs(true)).toBe(900);
  });
});

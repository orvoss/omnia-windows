import { beforeEach, describe, expect, it } from "vitest";
import type { ChatRow, MergeGroup } from "./core";
import { addSkipped, canMerge, readSkipped, roomsToMerge } from "./mergeReview";

const chat = (id: string, rest: string[] = []) => ({ room: { roomId: id } as ChatRow, roomIds: [id, ...rest], networks: [], latestMessage: 1 });
const group: MergeGroup = { key: "!a,!b,!c,!d", chats: [chat("!a", ["!b"]), chat("!c"), chat("!d")] };

describe("merge review", () => {
  beforeEach(() => localStorage.clear());

  it("merges the main rooms of the ticked chats, in order", () => {
    expect(roomsToMerge(group, new Set())).toEqual(["!a", "!c", "!d"]);
    expect(roomsToMerge(group, new Set(["!c"]))).toEqual(["!a", "!d"]);
  });
  it("needs two ticked chats to merge", () => {
    expect(canMerge(group, new Set(["!c"]))).toBe(true);
    expect(canMerge(group, new Set(["!c", "!d"]))).toBe(false);
  });
  it("remembers the groups that aren't the same, once each, on this computer", () => {
    expect(readSkipped()).toEqual([]);
    addSkipped("x");
    expect(addSkipped("x")).toEqual(["x"]);
    expect(addSkipped("y")).toEqual(["x", "y"]);
    expect(readSkipped()).toEqual(["x", "y"]);
  });
  it("reads nothing from a damaged store", () => {
    localStorage.setItem("omnia.mergeReview.skipped", "{nope");
    expect(readSkipped()).toEqual([]);
  });
});

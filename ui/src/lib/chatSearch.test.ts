import { describe, expect, it } from "vitest";
import { newestFirst } from "./chatSearch";
import type { MessageResult } from "./search";

const result = (eventId: string, timestamp: number): MessageResult => ({
  chatRoomId: "!a:x",
  roomId: "!a:x",
  eventId,
  chatName: "Ana",
  chatAvatar: null,
  network: null,
  isDm: true,
  senderName: "Ana",
  own: false,
  body: "hello",
  timestamp,
});

describe("search in a chat", () => {
  it("shows the newest message first, across pages", () => {
    const sorted = newestFirst([result("$old", 1), result("$new", 9), result("$mid", 5)]);
    expect(sorted.map((r) => r.eventId)).toEqual(["$new", "$mid", "$old"]);
  });
  it("leaves the list it was given alone", () => {
    const list = [result("$a", 1), result("$b", 2)];
    newestFirst(list);
    expect(list.map((r) => r.eventId)).toEqual(["$a", "$b"]);
  });
});

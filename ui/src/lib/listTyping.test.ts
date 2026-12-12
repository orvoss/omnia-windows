import { describe, expect, it } from "vitest";
import { MAX_WATCHED, previewTypingText, roomsToWatch, typingIn } from "./listTyping";

const chat = (roomId: string, mergedRoomIds: string[] = []) => ({ roomId, mergedRoomIds });

describe("typing in the chat list", () => {
  it("finds who is typing in any room of a merged chat", () => {
    const typing = { "!b": ["Ann"], "!c": ["Bo", "Cy"] };
    expect(typingIn(chat("!a", ["!b", "!c"]), typing)).toEqual(["Ann", "Bo", "Cy"]);
    expect(typingIn(chat("!a"), typing)).toBeNull();
    expect(typingIn(chat("!a"), {})).toBeNull();
  });

  it("says typing… in a DM, or when the one typing is the chat's name or isn't known", () => {
    expect(previewTypingText(["Ann"], { isDm: true, name: "Ann" })).toBe("typing…");
    expect(previewTypingText(["Bo"], { isDm: true, name: "Ann" })).toBe("typing…");
    expect(previewTypingText(["Ann"], { isDm: false, name: "Ann" })).toBe("typing…");
    expect(previewTypingText([""], { isDm: false, name: "Family" })).toBe("typing…");
    expect(previewTypingText([" "], { isDm: false, name: "Family" })).toBe("typing…");
  });

  it("names one person in a group and counts several", () => {
    const group = { isDm: false, name: "Family" };
    expect(previewTypingText(["Ann"], group)).toBe("Ann is typing…");
    expect(previewTypingText(["Ann", ""], group)).toBe("Ann is typing…");
    expect(previewTypingText(["Ann", "Bo"], group)).toBe("2 people are typing…");
    expect(previewTypingText(["Ann", "Bo", "Cy"], group)).toBe("3 people are typing…");
  });

  it("watches the visible rows' rooms and the pinned chats', each once, up to the limit", () => {
    expect(roomsToWatch([chat("!a", ["!b"]), chat("!c")], [chat("!c"), chat("!d")])).toEqual(["!a", "!b", "!c", "!d"]);
    const many = Array.from({ length: MAX_WATCHED + 10 }, (_, i) => chat(`!r${i}`));
    expect(roomsToWatch(many, [])).toHaveLength(MAX_WATCHED);
  });
});

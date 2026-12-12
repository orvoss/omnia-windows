import { describe, expect, it } from "vitest";
import { listItems, lowPriorityHeaderAt, neighbourChat, quickReminderTimes } from "./chatList";

const rows = (...low: boolean[]) => low.map((lowPriority) => ({ lowPriority }));

describe("section header", () => {
  it("goes before the first low-priority row", () => {
    expect(lowPriorityHeaderAt(rows(false, false, true, true))).toBe(2);
    expect(listItems(rows(false, true, true)).map((i) => i.kind)).toEqual(["row", "header", "row", "row"]);
  });

  it("is left out with no low-priority rows or only low-priority rows", () => {
    expect(lowPriorityHeaderAt(rows(false, false))).toBeNull();
    expect(lowPriorityHeaderAt(rows(true, true))).toBeNull();
    expect(listItems(rows(true, true))).toHaveLength(2);
    expect(listItems([])).toEqual([]);
  });

  it("keeps row indexes pointing at the rows", () => {
    const items = listItems(rows(false, true));
    expect(items[2]).toEqual({ kind: "row", index: 1 });
  });
});

describe("quick reminder times", () => {
  const at = (h: number, m = 0) => new Date(2026, 10, 5, h, m).getTime();

  it("offers all three in the morning", () => {
    const times = quickReminderTimes(at(10));
    expect(times.map((t) => t.at)).toEqual([at(11), at(18), new Date(2026, 10, 6, 9).getTime()]);
  });

  it("leaves out tonight when 6 pm is less than an hour away or past", () => {
    expect(quickReminderTimes(at(17, 30)).map((t) => t.label)).toEqual(["In 1 hour", "Tomorrow, 9 am"]);
    expect(quickReminderTimes(at(21)).map((t) => t.label)).toEqual(["In 1 hour", "Tomorrow, 9 am"]);
  });

  it("puts tomorrow on the next calendar day, also after midnight", () => {
    expect(quickReminderTimes(at(0, 30))[2].at).toBe(new Date(2026, 10, 6, 9).getTime());
    expect(quickReminderTimes(new Date(2026, 11, 31, 23).getTime()).at(-1)!.at).toBe(new Date(2027, 0, 1, 9).getTime());
  });
});

describe("neighbourChat", () => {
  const chats = [{ roomId: "a" }, { roomId: "b" }, { roomId: "c" }];
  it("moves one chat and stops at the ends", () => {
    expect(neighbourChat(chats, "b", 1)?.roomId).toBe("c");
    expect(neighbourChat(chats, "b", -1)?.roomId).toBe("a");
    expect(neighbourChat(chats, "c", 1)?.roomId).toBe("c");
    expect(neighbourChat(chats, "a", -1)?.roomId).toBe("a");
  });
  it("starts from an end when no chat is open", () => {
    expect(neighbourChat(chats, null, 1)?.roomId).toBe("a");
    expect(neighbourChat(chats, null, -1)?.roomId).toBe("c");
    expect(neighbourChat([], null, 1)).toBeNull();
  });
});

import { fromDateTimeInputs, matchingChats, toDateTimeInputs } from "./chatList";

describe("date and time inputs", () => {
  it("round-trip a local time to the minute", () => {
    const at = new Date(2026, 10, 3, 9, 5).getTime();
    expect(toDateTimeInputs(at)).toEqual({ date: "2026-11-03", time: "09:05" });
    expect(fromDateTimeInputs("2026-11-03", "09:05")).toBe(at);
  });
  it("are null until both are filled in", () => {
    expect(fromDateTimeInputs("", "09:05")).toBeNull();
    expect(fromDateTimeInputs("2026-11-03", "")).toBeNull();
  });
});

describe("matchingChats", () => {
  const chats = [{ name: "Zoë Smith" }, { name: "Climbing crew" }, { name: "Mum" }];
  it("finds every word, ignoring case and accents", () => {
    expect(matchingChats(chats, "zoe").map((c) => c.name)).toEqual(["Zoë Smith"]);
    expect(matchingChats(chats, "crew CLIMB").map((c) => c.name)).toEqual(["Climbing crew"]);
    expect(matchingChats(chats, "  ")).toHaveLength(3);
    expect(matchingChats(chats, "xyz")).toEqual([]);
  });
});

import { describe, expect, it } from "vitest";
import { highlight, matchesHidden } from "./search";

describe("search highlighting", () => {
  it("marks every word of the query, any case", () => {
    expect(highlight("Dinner at Mum's on Friday", "mum friday")).toEqual([
      { text: "Dinner at ", hit: false },
      { text: "Mum", hit: true },
      { text: "'s on ", hit: false },
      { text: "Friday", hit: true },
    ]);
  });

  it("leaves text alone with no query, and reads the query as text", () => {
    expect(highlight("a.b", "  ")).toEqual([{ text: "a.b", hit: false }]);
    expect(highlight("a.b (c)", "(c)")).toEqual([
      { text: "a.b ", hit: false },
      { text: "(c)", hit: true },
    ]);
  });
});

describe("the hidden chats entry", () => {
  it("is offered for hid, hidden and hidden chats, any case", () => {
    for (const q of ["hid", "Hidden", " hidden ", "hidden chats", "hidden ch"]) expect(matchesHidden(q)).toBe(true);
  });
  it("is not offered for other queries", () => {
    for (const q of ["", "hi", "h", "den", "chats", "mum", "hiddenmum"]) expect(matchesHidden(q)).toBe(false);
  });
});

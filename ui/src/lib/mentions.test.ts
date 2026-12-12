import { describe, expect, it } from "vitest";
import { activeMention, insertMention, searchMembers, type Member } from "./mentions";

const m = (userId: string, name: string): Member => ({ userId, name, avatar: null });
const people = [m("@ana:s", "Ana Souza"), m("@ben:s", "Ben Hall"), m("@jo:s", "Joanna"), m("@x_99:s", "Zed")];

describe("activeMention", () => {
  it("finds the @word at the cursor", () => {
    expect(activeMention("hi @an", 6)).toEqual({ start: 3, query: "an" });
    expect(activeMention("@", 1)).toEqual({ start: 0, query: "" });
    expect(activeMention("hi @Ana So", 10)).toEqual({ start: 3, query: "Ana So" });
  });
  it("ignores emails, a lone @ before a space and line breaks", () => {
    expect(activeMention("me@host", 7)).toBeNull();
    expect(activeMention("at @ 5pm", 5)).toBeNull();
    expect(activeMention("@ana\nnext", 9)).toBeNull();
    expect(activeMention("no at sign", 5)).toBeNull();
  });
});

describe("searchMembers", () => {
  it("matches names by start, word start and inside, accents ignored", () => {
    expect(searchMembers(people, "an").map((x) => x.name)).toEqual(["Ana Souza", "Joanna"]);
    expect(searchMembers(people, "sou").map((x) => x.name)).toEqual(["Ana Souza"]);
    expect(searchMembers([m("@e:s", "Éloïse")], "elo")).toHaveLength(1);
  });
  it("matches user ids and fuzzy letters, and lists everyone for an empty query", () => {
    expect(searchMembers(people, "x_9")[0].name).toBe("Zed");
    expect(searchMembers(people, "bhl")[0].name).toBe("Ben Hall");
    expect(searchMembers(people, "")).toHaveLength(4);
    expect(searchMembers(people, "qq")).toEqual([]);
  });
  it("stops at the limit", () => {
    expect(searchMembers(people, "", 2)).toHaveLength(2);
  });
});

it("insertMention puts @name and a space where the query was", () => {
  expect(insertMention("hi @an there", 3, 6, "Ana Souza")).toEqual({ text: "hi @Ana Souza  there", cursor: 14 });
});

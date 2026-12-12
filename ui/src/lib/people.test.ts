import { describe, expect, it } from "vitest";
import type { ChatRow, Contact, ContactChat } from "./core";
import {
  addPerson,
  addablePeople,
  anchorAfterSeparate,
  canMergePerson,
  chatLabel,
  chatTabs,
  mergePerson,
  nameLetter,
  notThisPerson,
  peopleItems,
  personEntry,
  personName,
  personPhone,
  personRooms,
  renamePerson,
  shownPeople,
  sortPeople,
} from "./people";

const chat = (roomId: string, networks: ContactChat["networks"], extra: Partial<ContactChat> = {}): ContactChat => ({
  roomId,
  networks,
  name: roomId,
  roomIds: [roomId],
  phone: null,
  latestMessage: null,
  ...extra,
});

const alice: Contact = {
  chats: [chat("!tg", ["telegram"]), chat("!wa", ["whatsapp", "signal"], { roomIds: ["!wa", "!sig"], phone: "+61400000001" })],
  contactName: null,
};

const row = (roomId: string, name: string, person: Contact | null): ChatRow => ({ roomId, name, person }) as ChatRow;

describe("People's contact card", () => {
  it("finds the person from any room of any of their chats", () => {
    const rows = [row("!bob", "Bob", { chats: [chat("!bob", ["signal"])], contactName: null }), row("!tg", "Alice", alice)];
    expect(personEntry(rows, "!sig")?.name).toBe("Alice");
    expect(personEntry(rows, "!bob")?.name).toBe("Bob");
    expect(personEntry(rows, "!nobody")).toBeNull();
    expect(personEntry(rows, null)).toBeNull();
  });

  it("lists every room, the number, and the name the user gave", () => {
    expect(personRooms(alice)).toEqual(["!tg", "!wa", "!sig"]);
    expect(personPhone(alice)).toBe("+61400000001");
    expect(personPhone({ chats: [chat("!x", [])], contactName: null })).toBeNull();
    expect(personName({ name: "Alice" }, alice)).toBe("Alice");
    expect(personName({ name: "Alice" }, { ...alice, contactName: "Mum" })).toBe("Mum");
  });

  it("labels a chat by its networks, else its name", () => {
    expect(chatLabel(alice.chats[1])).toBe("WhatsApp + Signal");
    expect(chatLabel({ networks: [], name: "Mum" })).toBe("Mum");
  });

  it("says a chat is not this person, moving the card to another of their chats", () => {
    expect(notThisPerson(alice, "!wa")).toEqual({
      change: { type: "separateContact", rooms: ["!wa", "!sig"], otherRooms: ["!tg"] },
      next: "!tg",
    });
    expect(notThisPerson({ chats: [alice.chats[0]], contactName: null }, "!tg")).toBeNull();
    expect(notThisPerson(alice, "!other")).toBeNull();
  });

  it("adds another person's chats, renames, and merges", () => {
    const bob: Contact = { chats: [chat("!bob", ["signal"])], contactName: null };
    expect(addPerson(alice, bob)).toEqual({ type: "linkContact", rooms: ["!tg", "!wa", "!sig"], otherRooms: ["!bob"] });
    expect(renamePerson(alice, " Mum ")).toEqual({ type: "setContactName", rooms: ["!tg", "!wa", "!sig"], name: "Mum" });
    expect(renamePerson(alice, "  ")).toMatchObject({ name: null });
    expect(canMergePerson(bob)).toBe(false);
    expect(mergePerson(bob)).toBeNull();
    expect(mergePerson(alice)).toEqual([
      { type: "linkContact", rooms: ["!tg"], otherRooms: ["!wa", "!sig"] },
      { type: "mergeAll", rooms: ["!tg", "!wa"] },
    ]);
  });

  it("keeps the card on a person's chat unless it was the one taken out", () => {
    expect(anchorAfterSeparate("!sig", alice, "!wa", "!tg")).toBe("!tg");
    expect(anchorAfterSeparate("!wa", alice, "!wa", "!tg")).toBe("!tg");
    expect(anchorAfterSeparate("!tg", alice, "!wa", "!tg")).toBe("!tg");
    expect(anchorAfterSeparate("!tg", alice, "!tg", "!wa")).toBe("!wa");
    expect(anchorAfterSeparate(null, alice, "!wa", "!tg")).toBeNull();
  });

  it("offers the other people, filtered by name", () => {
    const rows = [row("!tg", "Alice", alice), row("!bob", "Bob", alice), row("!carol", "Carol", alice), row("!folder", "Folder", null)];
    expect(addablePeople(rows, rows[0], "").map((r) => r.name)).toEqual(["Bob", "Carol"]);
    expect(addablePeople(rows, rows[0], " CAR ").map((r) => r.name)).toEqual(["Carol"]);
  });
});

describe("People's list", () => {
  const names = (rows: { name: string }[]) => rows.map((r) => r.name);
  const named = (...list: string[]) => list.map((name) => ({ name }));

  it("sorts A to Z ignoring case and accents, with names that start with no letter last", () => {
    const sorted = sortPeople(named("zoe", "Émile", "bob", "+61 400 111 222", "Alice", "élodie", "Ana", "42 Club", "Edgar"));
    expect(names(sorted)).toEqual(["Alice", "Ana", "bob", "Edgar", "élodie", "Émile", "zoe", "+61 400 111 222", "42 Club"]);
  });

  it("keeps the given order for names that sort the same", () => {
    const a = { name: "Sam", id: 1 };
    const b = { name: "sam", id: 2 };
    expect(sortPeople([b, a]).map((r) => r.id)).toEqual([2, 1]);
    expect(sortPeople([a, b]).map((r) => r.id)).toEqual([1, 2]);
  });

  it("puts numbers in order of their value, not digit by digit", () => {
    expect(names(sortPeople(named("Room 10", "Room 9")))).toEqual(["Room 9", "Room 10"]);
  });

  it("files a name under its first letter in capitals, accents dropped, else under #", () => {
    expect(nameLetter("alice")).toBe("A");
    expect(nameLetter("Émile")).toBe("E");
    expect(nameLetter("  zoe")).toBe("Z");
    expect(nameLetter("Дмитрий")).toBe("Д");
    expect(nameLetter("+61 400")).toBe("#");
    expect(nameLetter("42 Club")).toBe("#");
    expect(nameLetter("")).toBe("#");
    expect(nameLetter("🙂 Fun")).toBe("#");
  });

  it("puts a header before each new letter, with # at the end", () => {
    const sorted = sortPeople(named("Bob", "Ana", "Alice", "Émile", "+61 400", "Edgar"));
    expect(peopleItems(sorted)).toEqual([
      { kind: "header", key: "letter:A", label: "A" },
      { kind: "row", index: 0 },
      { kind: "row", index: 1 },
      { kind: "header", key: "letter:B", label: "B" },
      { kind: "row", index: 2 },
      { kind: "header", key: "letter:E", label: "E" },
      { kind: "row", index: 3 },
      { kind: "row", index: 4 },
      { kind: "header", key: "letter:#", label: "#" },
      { kind: "row", index: 5 },
    ]);
    expect(peopleItems([])).toEqual([]);
  });

  it("narrows by name as you type, any case and accents, then sorts what is left", () => {
    const rows = named("Zoë Park", "Mum", "zoe Lee", "Émile Zola", "Bob");
    expect(names(shownPeople(rows, ""))).toEqual(["Bob", "Émile Zola", "Mum", "zoe Lee", "Zoë Park"]);
    expect(names(shownPeople(rows, "ZOE"))).toEqual(["zoe Lee", "Zoë Park"]);
    expect(names(shownPeople(rows, "emile zo"))).toEqual(["Émile Zola"]);
    expect(names(shownPeople(rows, "  "))).toEqual(["Bob", "Émile Zola", "Mum", "zoe Lee", "Zoë Park"]);
    expect(shownPeople(rows, "nobody")).toEqual([]);
  });

  it("sorts by the name omnia shows, which is the contact's name when they have one", () => {
    // The core already puts the contact's name in the row's name.
    const rows = [row("!a", "Mum", { chats: [chat("!a", ["whatsapp"], { name: "Alice" })], contactName: "Mum" }), row("!b", "Bob", null)];
    expect(names(sortPeople(rows))).toEqual(["Bob", "Mum"]);
  });
});

describe("the chat header's network tabs", () => {
  it("has a tab per chat for a person with two or more, the open one current", () => {
    expect(chatTabs(alice, "!tg")).toEqual([
      { roomId: "!tg", label: "Telegram", networks: ["telegram"], current: true },
      { roomId: "!wa", label: "WhatsApp + Signal", networks: ["whatsapp", "signal"], current: false },
    ]);
  });

  it("counts a merged chat once, current from any of its rooms", () => {
    expect(chatTabs(alice, "!sig")?.map((t) => t.current)).toEqual([false, true]);
    expect(chatTabs(alice, "!wa")?.map((t) => t.current)).toEqual([false, true]);
  });

  it("has none for one chat, no person, or a chat that isn't theirs", () => {
    expect(chatTabs({ chats: [alice.chats[0]], contactName: null }, "!tg")).toBeNull();
    expect(chatTabs(null, "!tg")).toBeNull();
    expect(chatTabs(alice, null)).toBeNull();
    expect(chatTabs(alice, "!other")).toBeNull();
  });
});

import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Contact, ContactChat, SettingsChange } from "./core";

const changes: SettingsChange[] = [];
vi.mock("./core", () => ({
  core: { changeSettings: async (c: SettingsChange) => void changes.push(c) },
  errorText: String,
}));
const dialogs: unknown[] = [];
const menus: { items: unknown[] }[] = [];
vi.mock("./overlays", () => ({
  askForName: (d: unknown) => dialogs.push(d),
  attempt: (p: Promise<unknown>) => p,
  openContextMenu: (m: { items: unknown[] }) => menus.push(m),
  showError: () => {},
}));

import { closeContact, contactAnchor, openContact } from "./people";
import { notThisPersonItems, personMenuItems, separateLabel, type PersonRow } from "./personMenu";
import type { MenuItem } from "./overlays";

const chat = (roomId: string, networks: ContactChat["networks"], extra: Partial<ContactChat> = {}): ContactChat => ({
  roomId,
  networks,
  name: "Alice",
  roomIds: [roomId],
  phone: null,
  latestMessage: null,
  ...extra,
});
const two: Contact = { chats: [chat("!tg", ["telegram"]), chat("!wa", ["whatsapp", "signal"], { roomIds: ["!wa", "!sig"], name: "Ali" })], contactName: null };
const one: Contact = { chats: [chat("!tg", ["telegram"])], contactName: null };
const personRow = (person: Contact): PersonRow => ({ roomId: "!tg", id: "!tg", name: "Alice", person }) as PersonRow;
const labels = (items: MenuItem[]) => items.flatMap((i) => (i.kind === "item" || i.kind === "submenu" ? [i.label] : []));
const find = (items: MenuItem[], label: string) => items.find((i) => i.kind === "item" && i.label === label) as Extract<MenuItem, { kind: "item" }>;

beforeEach(() => {
  changes.length = 0;
  dialogs.length = 0;
  menus.length = 0;
  closeContact();
});

describe("a person's right-click menu", () => {
  it("has Rename, Add a chat and Hide for a person with one chat", () => {
    expect(labels(personMenuItems(personRow(one)))).toEqual(["Rename…", "Add a chat…", "Hide"]);
  });

  it("adds Merge chats and Not this person for two or more chats, in that order", () => {
    expect(labels(personMenuItems(personRow(two)))).toEqual(["Rename…", "Merge chats", "Add a chat…", "Not this person", "Hide"]);
  });

  it("hides every room of every chat of the person", async () => {
    find(personMenuItems(personRow(two)), "Hide").onSelect();
    await Promise.resolve();
    expect(changes).toEqual([{ type: "hide", rooms: ["!tg", "!wa", "!sig"], hidden: true }]);
  });

  it("merges the chats: the contact first, then one chat", async () => {
    find(personMenuItems(personRow(two)), "Merge chats").onSelect();
    await new Promise((r) => setTimeout(r, 0));
    expect(changes).toEqual([
      { type: "linkContact", rooms: ["!tg"], otherRooms: ["!wa", "!sig"] },
      { type: "mergeAll", rooms: ["!tg", "!wa"] },
    ]);
  });

  it("asks for a name, starting from the shown one", async () => {
    find(personMenuItems(personRow(two)), "Rename…").onSelect();
    const dialog = dialogs[0] as { initial: string; onSubmit: (name: string) => void };
    expect(dialog.initial).toBe("Alice");
    dialog.onSubmit("  Mum ");
    await Promise.resolve();
    expect(changes).toEqual([{ type: "setContactName", rooms: ["!tg", "!wa", "!sig"], name: "Mum" }]);
  });

  it("opens the contact card on the picker for Add a chat", () => {
    find(personMenuItems(personRow(one)), "Add a chat…").onSelect();
    expect(contactAnchor()).toBe("!tg");
  });

  it("has the person's chats in a submenu for Not this person", async () => {
    const submenu = personMenuItems(personRow(two)).find((i) => i.kind === "submenu" && i.label === "Not this person") as Extract<MenuItem, { kind: "submenu" }>;
    expect(submenu).toBeDefined();
    expect(menus).toHaveLength(0);
    expect(labels(submenu.items)).toEqual(["Telegram", "WhatsApp + Signal (Ali)"]);
    find(submenu.items, "WhatsApp + Signal (Ali)").onSelect();
    await Promise.resolve();
    expect(changes).toEqual([{ type: "separateContact", rooms: ["!wa", "!sig"], otherRooms: ["!tg"] }]);
  });

  it("moves the open card off a chat that was taken out of the person", () => {
    openContact("!sig");
    find(notThisPersonItems(two, "Alice"), "WhatsApp + Signal (Ali)").onSelect();
    expect(contactAnchor()).toBe("!tg");
    // A card on another of the person's chats stays where it is.
    openContact("!tg");
    find(notThisPersonItems(two, "Alice"), "WhatsApp + Signal (Ali)").onSelect();
    expect(contactAnchor()).toBe("!tg");
  });

  it("names a chat by its networks, and by its own name when that differs from the person's", () => {
    expect(separateLabel(chat("!a", ["telegram"]), "Alice")).toBe("Telegram");
    expect(separateLabel(chat("!a", ["telegram"], { name: "Ali" }), "Alice")).toBe("Telegram (Ali)");
    expect(separateLabel(chat("!a", [], { name: "Mum" }), "Alice")).toBe("Mum");
  });
});

import { describe, expect, it } from "vitest";
import type { ChatRow, WireChatRow } from "./core";
import { nextFolderChats, refillFolders, withFolderChats, withFolderChatsIn } from "./chatListWire";

const chat = (id: string): ChatRow =>
  ({ id, roomId: id, name: id, folder: null }) as unknown as ChatRow;
const wireFolder = (id: string, chatCount: number): WireChatRow =>
  ({ id: `omnia_folder_${id}`, roomId: "!x", name: id, folder: { id, chatCount } }) as unknown as WireChatRow;

describe("folder chats sent apart from their rows", () => {
  it("are added to the known ones", () => {
    const known = { fam: [chat("!mum")], work: [chat("!boss")] };
    expect(nextFolderChats(known, undefined)).toBe(known);
    expect(nextFolderChats(known, { fam: [chat("!dad")] })).toEqual({ fam: [chat("!dad")], work: [chat("!boss")] });
  });

  it("are put back into a folder row, as a copy", () => {
    const known = { fam: [chat("!mum"), chat("!dad")] };
    const row = withFolderChats(wireFolder("fam", 2), known);
    expect(row.folder?.chats.map((c) => c.id)).toEqual(["!mum", "!dad"]);
    expect(row.folder?.chats).not.toBe(known.fam);
    expect(row.folder?.chatCount).toBe(2);
  });

  it("leave chats and rows that came whole as they are", () => {
    const plain = chat("!a") as WireChatRow;
    expect(withFolderChats(plain, {})).toBe(plain);
    const whole = { ...wireFolder("fam", 1), folder: { id: "fam", chatCount: 1, chats: [chat("!mum")] } };
    expect(withFolderChats(whole, {})).toBe(whole);
  });

  it("report a folder whose chats aren't known", () => {
    const missing: string[] = [];
    expect(withFolderChats(wireFolder("gone", 1), {}, missing).folder?.chats).toEqual([]);
    expect(missing).toEqual(["gone"]);
  });

  it("are filled into every kind of diff", () => {
    const known = { fam: [chat("!mum")] };
    const reset = withFolderChatsIn({ op: "reset", values: [chat("!a") as WireChatRow, wireFolder("fam", 1)] }, known);
    expect(reset.op === "reset" && reset.values[1].folder?.chats.map((c) => c.id)).toEqual(["!mum"]);
    const set = withFolderChatsIn({ op: "set", index: 0, value: wireFolder("fam", 1) }, known);
    expect(set.op === "set" && set.value.folder?.chats.length).toBe(1);
    expect(withFolderChatsIn({ op: "remove", index: 3 }, known)).toEqual({ op: "remove", index: 3 });
  });

  it("refill rows already in the list", () => {
    const list = [chat("!a"), withFolderChats(wireFolder("fam", 1), { fam: [chat("!mum")] }), withFolderChats(wireFolder("work", 1), { work: [chat("!boss")] })];
    refillFolders(list, { fam: [chat("!mum"), chat("!dad")] });
    expect(list[1].folder?.chats.map((c) => c.id)).toEqual(["!mum", "!dad"]);
    expect(list[2].folder?.chats.map((c) => c.id)).toEqual(["!boss"]);
  });
});

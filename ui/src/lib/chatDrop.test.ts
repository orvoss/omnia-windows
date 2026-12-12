import { describe, expect, it } from "vitest";
import type { ChatRow } from "./core";
import { dragItems, dragLabel, dropAction } from "./chatDrop";
import type { ListRow } from "./folderOpen";

const chat = (id: string, extra: Partial<ChatRow> = {}, parent: string | null = null): ListRow => ({
  row: { id, roomId: id, mergedRoomIds: [], name: `Chat ${id}`, folder: null, invited: false, pinned: false, ...extra } as ChatRow,
  parent,
});
const folder = (id: string): ListRow => ({
  row: { id: `omnia_folder_${id}`, roomId: "!x", mergedRoomIds: [], name: id, folder: { id, chatCount: 1, chats: [] }, invited: false, pinned: false } as unknown as ChatRow,
  parent: null,
});

describe("dropping chats", () => {
  it("on a folder moves them into it, a merged chat's rooms too", () => {
    const merged = chat("!m", { mergedRoomIds: ["!m2"] });
    expect(dropAction([chat("!a"), merged], { kind: "folder", id: "fam" })).toEqual({ kind: "addToFolder", folder: "fam", rooms: ["!a", "!m", "!m2"] });
  });
  it("on a folder moves a chat of another folder, and leaves out those already in it", () => {
    expect(dropAction([chat("!a", {}, "work"), chat("!b", {}, "fam")], { kind: "folder", id: "fam" })).toEqual({ kind: "addToFolder", folder: "fam", rooms: ["!a"] });
  });
  it("on the folder they are in does nothing", () => {
    expect(dropAction([chat("!a", {}, "fam")], { kind: "folder", id: "fam" })).toBeNull();
  });
  it("on the pinned circles pins the ones that aren't", () => {
    expect(dropAction([chat("!a"), chat("!b", { pinned: true })], { kind: "pinned" })).toEqual({ kind: "pin", rooms: ["!a"] });
    expect(dropAction([chat("!b", { pinned: true })], { kind: "pinned" })).toBeNull();
  });
  it("on the pinned circles leaves out chats in a folder", () => {
    expect(dropAction([chat("!a", {}, "fam")], { kind: "pinned" })).toBeNull();
  });
  it("on the plain list takes chats out of their folder", () => {
    expect(dropAction([chat("!a", {}, "fam"), chat("!b")], { kind: "list" })).toEqual({ kind: "removeFromFolder", rooms: ["!a"] });
  });
  it("on the plain list does nothing for chats that are not in a folder", () => {
    expect(dropAction([chat("!a")], { kind: "list" })).toBeNull();
  });
  it("never moves folders or invites", () => {
    expect(dropAction([folder("x")], { kind: "folder", id: "fam" })).toBeNull();
    expect(dropAction([chat("!i", { invited: true })], { kind: "pinned" })).toBeNull();
  });
});

describe("what a drag carries", () => {
  const listed = [chat("!a"), chat("!b"), folder("f"), chat("!c", {}, "f")];
  it("is the row, when it isn't one of the selected chats", () => {
    expect(dragItems(listed[0], new Set(["!b"]), listed).map((i) => i.row.id)).toEqual(["!a"]);
    expect(dragItems(listed[0], new Set(), listed).map((i) => i.row.id)).toEqual(["!a"]);
  });
  it("is every selected chat, when it is one of them", () => {
    expect(dragItems(listed[1], new Set(["!a", "!b", "!c"]), listed).map((i) => i.row.id)).toEqual(["!a", "!b", "!c"]);
  });
  it("is nothing for a folder", () => {
    expect(dragItems(listed[2], new Set(), listed)).toEqual([]);
  });
  it("is labelled with the chat's name, or the count", () => {
    expect(dragLabel([listed[0]])).toBe("Chat !a");
    expect(dragLabel([listed[0], listed[1]])).toBe("2 chats");
  });
});

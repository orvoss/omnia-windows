import { describe, expect, it } from "vitest";
import type { ChatRow } from "./core";
import { flattenFolders, listedChats, parseOpenFolders, treeKey, withFolderOpen } from "./folderOpen";

const chat = (id: string, extra: Partial<ChatRow> = {}): ChatRow => ({ id, roomId: id, mergedRoomIds: [], name: id, folder: null, ...extra }) as ChatRow;
const folderRow = (id: string, chats: ChatRow[]): ChatRow => chat(`omnia_folder_${id}`, { folder: { id, chatCount: chats.length, chats } });

const family = folderRow("fam", [chat("!mum"), chat("!dad")]);
const work = folderRow("work", [chat("!boss")]);
const rows = [chat("!a"), family, chat("!b"), work];
const ids = (list: { row: ChatRow }[]) => list.map((l) => l.row.id);

describe("open folders", () => {
  it("shows a closed folder as one row", () => {
    expect(ids(flattenFolders(rows, new Set()))).toEqual(["!a", "omnia_folder_fam", "!b", "omnia_folder_work"]);
  });

  it("puts an open folder's chats under it, indented by their parent", () => {
    const list = flattenFolders(rows, new Set(["fam"]));
    expect(ids(list)).toEqual(["!a", "omnia_folder_fam", "!mum", "!dad", "!b", "omnia_folder_work"]);
    expect(list.map((l) => l.parent)).toEqual([null, null, "fam", "fam", null, null]);
  });

  it("opens several folders at once", () => {
    expect(ids(flattenFolders(rows, new Set(["fam", "work"])))).toEqual(["!a", "omnia_folder_fam", "!mum", "!dad", "!b", "omnia_folder_work", "!boss"]);
  });

  it("ignores open folders that no longer exist", () => {
    expect(ids(flattenFolders(rows, new Set(["gone"])))).toHaveLength(4);
  });

  it("puts an open pinned folder's row first, with its chats", () => {
    const pinned = folderRow("pin", [chat("!p1")]);
    expect(ids(flattenFolders(rows, new Set(["pin"]), [pinned]))).toEqual(["omnia_folder_pin", "!p1", ...ids(flattenFolders(rows, new Set()))]);
    expect(ids(flattenFolders(rows, new Set(), [pinned]))).toHaveLength(4);
  });

  it("finds every chat, a closed folder's too", () => {
    expect(listedChats([chat("!pin")], rows).map((c) => c.id)).toEqual(["!pin", "!a", "omnia_folder_fam", "!mum", "!dad", "!b", "omnia_folder_work", "!boss"]);
  });

  it("opens and closes without changing the set it was given", () => {
    const none = new Set<string>();
    const one = withFolderOpen(none, "fam", true);
    expect([...one]).toEqual(["fam"]);
    expect(none.size).toBe(0);
    expect(withFolderOpen(one, "fam", false).size).toBe(0);
  });

  it("reads the stored list, and nothing from anything else", () => {
    expect(parseOpenFolders('["a","b"]')).toEqual(["a", "b"]);
    expect(parseOpenFolders('["a",3,null]')).toEqual(["a"]);
    for (const text of [null, "", "nope", '{"a":1}', "5"]) expect(parseOpenFolders(text)).toEqual([]);
  });
});

describe("keys on a row", () => {
  const folder = (open: boolean) => ({ isFolder: true, open, parent: null });
  const inside = { isFolder: false, open: false, parent: "fam" };
  const plain = { isFolder: false, open: false, parent: null };

  it("Enter opens or closes a folder and does nothing special on a chat", () => {
    expect(treeKey("Enter", folder(false))).toBe("toggle");
    expect(treeKey("Enter", folder(true))).toBe("toggle");
    expect(treeKey("Enter", plain)).toBeNull();
  });
  it("Right opens a folder, then goes to its first chat", () => {
    expect(treeKey("ArrowRight", folder(false))).toBe("open");
    expect(treeKey("ArrowRight", folder(true))).toBe("firstChild");
    expect(treeKey("ArrowRight", plain)).toBeNull();
  });
  it("Left closes an open folder, or goes from a chat to its folder", () => {
    expect(treeKey("ArrowLeft", folder(true))).toBe("close");
    expect(treeKey("ArrowLeft", folder(false))).toBeNull();
    expect(treeKey("ArrowLeft", inside)).toBe("parent");
    expect(treeKey("ArrowLeft", plain)).toBeNull();
  });
  it("leaves other keys alone", () => {
    expect(treeKey("ArrowDown", folder(true))).toBeNull();
  });
});

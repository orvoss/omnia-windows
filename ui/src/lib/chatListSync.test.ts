import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatRow, CoreEvent } from "./core";

vi.mock("./core", () => ({
  core: { resendChatList: vi.fn(async () => {}), setChatListView: vi.fn(async () => {}) },
  errorText: String,
}));

import { core } from "./core";
import { handleCoreEvent, session, signedOut } from "./session";
import { flattenFolders } from "./folderOpen";

const row = (id: string): ChatRow => ({
  id,
  roomId: id,
  mergedRoomIds: [],
  name: id,
  avatar: null,
  network: null,
  mergedNetworks: [],
  isDm: true,
  invited: false,
  pinned: false,
  lowPriority: false,
  muted: false,
  unread: 0,
  mentions: 0,
  notifications: 0,
  markedUnread: false,
  preview: null,
  latestMessage: null,
  archived: false,
  reminderAt: null,
  snoozed: false,
  folder: null,
  code: null,
});

type ChatList = Extract<CoreEvent, { type: "chatList" }>;
const list = (seq: number, diffs: ChatList["diffs"], length: number): CoreEvent => ({
  type: "chatList",
  seq,
  diffs,
  length,
  pinned: [],
  unreadTotal: 0,
  networks: [],
});

describe("the chat list's diffs", () => {
  beforeEach(() => {
    signedOut();
    vi.mocked(core.resendChatList).mockClear();
  });

  it("are applied while they follow on", () => {
    handleCoreEvent(list(1, [{ op: "reset", values: [row("!a"), row("!b")] }], 2));
    handleCoreEvent(list(2, [{ op: "remove", index: 0 }], 1));
    expect(session.rooms.map((r) => r.id)).toEqual(["!b"]);
    expect(core.resendChatList).not.toHaveBeenCalled();
  });

  it("ask for the whole list after a missed update, once until it comes", () => {
    handleCoreEvent(list(1, [{ op: "reset", values: [row("!a"), row("!b")] }], 2));
    // Event 2 (which removed !a) never arrived: !a would stay, and !b would be removed instead.
    handleCoreEvent(list(3, [{ op: "remove", index: 0 }, { op: "insert", index: 0, value: row("!c") }], 2));
    expect(core.resendChatList).toHaveBeenCalledWith("an update was missed");
    handleCoreEvent(list(4, [{ op: "pushBack", value: row("!d") }], 2));
    expect(core.resendChatList).toHaveBeenCalledTimes(1);
    handleCoreEvent(list(5, [{ op: "reset", values: [row("!c"), row("!d")] }], 2));
    expect(session.rooms.map((r) => r.id)).toEqual(["!c", "!d"]);
    handleCoreEvent(list(7, [], 2));
    expect(core.resendChatList).toHaveBeenCalledTimes(2);
  });

  it("ask for the whole list when the rows don't match", () => {
    handleCoreEvent(list(1, [{ op: "reset", values: [row("!a")] }], 1));
    handleCoreEvent(list(2, [{ op: "pushBack", value: row("!a") }], 1));
    expect(core.resendChatList).toHaveBeenCalledWith("2 rows instead of 1");
  });

  it("ask for the whole list when a row is there twice", () => {
    handleCoreEvent(list(1, [{ op: "reset", values: [row("!a"), row("!a")] }], 2));
    expect(core.resendChatList).toHaveBeenCalledWith("a row is there twice");
  });
});

function wire(id: string, chatCount: number) {
  return { ...row(`omnia_folder_${id}`), folder: { id, chatCount } };
}
const event = (seq: number, rest: Partial<ChatList>): CoreEvent => ({ type: "chatList", seq, diffs: [], length: session.rooms.length, unreadTotal: 0, networks: [], ...rest });
const ids = (rows: readonly { id: string }[]) => rows.map((r) => r.id);

describe("the chat list's pinned chats and folder chats", () => {
  beforeEach(() => {
    signedOut();
    vi.mocked(core.resendChatList).mockClear();
  });

  it("keep the pinned chats when an event leaves them out", () => {
    handleCoreEvent(event(1, { diffs: [{ op: "reset", values: [row("!a")] }], length: 1, pinned: [row("!p"), row("!q")] }));
    handleCoreEvent(event(2, { diffs: [{ op: "pushBack", value: row("!b") }], length: 2 }));
    expect(ids(session.pinned)).toEqual(["!p", "!q"]);
    handleCoreEvent(event(3, { pinned: [] }));
    expect(session.pinned).toEqual([]);
    expect(core.resendChatList).not.toHaveBeenCalled();
  });

  it("put folder chats back into their rows, so opened folders look the same", () => {
    const whole = { ...row("omnia_folder_fam"), folder: { id: "fam", chatCount: 2, chats: [row("!mum"), row("!dad")] } };
    handleCoreEvent(event(1, { diffs: [{ op: "reset", values: [row("!a"), wire("fam", 2)] }], length: 2, pinned: [], folderChats: { fam: [row("!mum"), row("!dad")] } }));
    expect(session.rooms[1].folder?.chats.map((c) => c.id)).toEqual(["!mum", "!dad"]);
    const open = new Set(["fam"]);
    const asIfWhole = flattenFolders([row("!a"), whole], open).map((r) => [r.row.id, r.parent]);
    expect(flattenFolders(session.rooms, open, session.pinned).map((r) => [r.row.id, r.parent])).toEqual(asIfWhole);
    // The row changes (a new count) without its chats being sent again: they're kept.
    handleCoreEvent(event(2, { diffs: [{ op: "set", index: 1, value: { ...wire("fam", 2), unread: 4 } }] }));
    expect(session.rooms[1].unread).toBe(4);
    expect(session.rooms[1].folder?.chats.map((c) => c.id)).toEqual(["!mum", "!dad"]);
    // Only the chats change: the row stays and gets them.
    handleCoreEvent(event(3, { folderChats: { fam: [row("!dad")] } }));
    expect(session.rooms[1].folder?.chats.map((c) => c.id)).toEqual(["!dad"]);
    expect(core.resendChatList).not.toHaveBeenCalled();
  });

  it("put folder chats back into a pinned folder", () => {
    handleCoreEvent(event(1, { diffs: [{ op: "reset", values: [row("!a")] }], length: 1, pinned: [wire("pin", 1)], folderChats: { pin: [row("!p1")] } }));
    expect(flattenFolders(session.rooms, new Set(["pin"]), session.pinned).map((r) => r.row.id)).toEqual(["omnia_folder_pin", "!p1", "!a"]);
    handleCoreEvent(event(2, { folderChats: { pin: [row("!p1"), row("!p2")] } }));
    expect(session.pinned[0].folder?.chats.map((c) => c.id)).toEqual(["!p1", "!p2"]);
  });

  it("ask for the whole list when a folder's chats never came", () => {
    handleCoreEvent(event(1, { diffs: [{ op: "reset", values: [wire("fam", 1)] }], length: 1, pinned: [] }));
    expect(core.resendChatList).toHaveBeenCalledWith("no chats for folder fam");
    expect(session.rooms[0].folder?.chats).toEqual([]);
  });

  it("take every folder's chats again with a resend", () => {
    handleCoreEvent(event(1, { diffs: [{ op: "reset", values: [wire("fam", 1)] }], length: 1, pinned: [], folderChats: { fam: [row("!mum")] } }));
    handleCoreEvent(event(2, { diffs: [{ op: "reset", values: [wire("fam", 1), wire("work", 1)] }], length: 2, pinned: [row("!p")], folderChats: { fam: [row("!dad")], work: [row("!boss")] } }));
    expect(session.rooms.map((r) => r.folder?.chats.map((c) => c.id))).toEqual([["!dad"], ["!boss"]]);
    expect(ids(session.pinned)).toEqual(["!p"]);
    expect(core.resendChatList).not.toHaveBeenCalled();
  });
});

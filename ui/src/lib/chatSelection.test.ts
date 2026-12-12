import { describe, expect, it } from "vitest";
import { allSelected, archiveChange, selectAllOrNone, hiddenRoomsOf, hideChange, mutedRooms, selectionFacts, snoozeChange } from "./chatSelection";
import type { ChatRow } from "./core";

const chat = (roomId: string, extra: Partial<ChatRow> = {}): ChatRow =>
  ({ id: roomId, roomId, mergedRoomIds: [], name: roomId, unread: 0, mentions: 0, notifications: 0, markedUnread: false, ...extra }) as ChatRow;

// omnia-android's OmniaChatSelectionPresenterTest: the selection's actions are written once, not once per chat.
describe("chat selection's batch writes", () => {
  it("archives every selected chat in one write, or brings them all back when all are archived", () => {
    const chats = [chat("!a"), chat("!b", { archived: true })];
    expect(archiveChange(chats, selectionFacts(chats, new Set()).allArchived)).toEqual({ type: "archiveAll", rooms: ["!a", "!b"], archived: true });
    const archived = [chat("!a", { archived: true }), chat("!b", { archived: true })];
    expect(archiveChange(archived, selectionFacts(archived, new Set()).allArchived)).toEqual({ type: "archiveAll", rooms: ["!a", "!b"], archived: false });
  });

  it("hides every selected chat in one write when not all are hidden, shows them when all are", () => {
    const chats = [chat("!a"), chat("!b")];
    const some = selectionFacts(chats, new Set(["!b"]));
    expect(hideChange(chats, some.allHidden)).toEqual({ type: "hide", rooms: ["!a", "!b"], hidden: true });
    const one = [chat("!a")];
    expect(hideChange(one, selectionFacts(one, new Set(["!a"])).allHidden)).toEqual({ type: "hide", rooms: ["!a"], hidden: false });
  });

  it("hides a merged chat's every room", () => {
    const merged = [chat("!a", { mergedRoomIds: ["!a2"] })];
    expect(hideChange(merged, false)).toEqual({ type: "hide", rooms: ["!a", "!a2"], hidden: true });
  });

  it("snoozes every selected chat in one write, each under its name", () => {
    expect(snoozeChange([chat("!a", { name: "Alice" }), chat("!b", { name: "Bob" })], 123_456)).toEqual({
      type: "setReminders",
      chats: [
        { room: "!a", name: "Alice" },
        { room: "!b", name: "Bob" },
      ],
      at: 123_456,
      snooze: true,
    });
  });

  it("mutes every room of the selected chats in one call", () => {
    expect(mutedRooms([chat("!a", { mergedRoomIds: ["!a2"] }), chat("!b"), chat("!b")])).toEqual(["!a", "!a2", "!b"]);
  });

  it("counts a chat in a hidden folder as hidden", () => {
    const hidden = hiddenRoomsOf({ rooms: ["!a"], folders: ["work"] }, [
      { id: "work", rooms: ["!b", "!c"] },
      { id: "play", rooms: ["!d"] },
    ]);
    expect([...hidden].sort()).toEqual(["!a", "!b", "!c"]);
    const chats = [chat("!b"), chat("!c")];
    expect(selectionFacts(chats, hidden).allHidden).toBe(true);
    expect(hiddenRoomsOf(undefined, undefined).size).toBe(0);
  });
});

describe("select all", () => {
  const visible = [chat("!a"), chat("!folder", { folder: { id: "f", name: "F", chats: [] } as never }), chat("!b"), chat("!inv", { invited: true }), chat("!c")];

  it("picks every chat that can be selected, leaving out folders and invites", () => {
    expect(selectAllOrNone(visible, [])).toEqual(["!a", "!b", "!c"]);
  });

  it("keeps what was picked first and adds the rest in list order", () => {
    expect(selectAllOrNone(visible, ["!c"])).toEqual(["!c", "!a", "!b"]);
  });

  it("picks nothing when everything that can be selected already is", () => {
    expect(selectAllOrNone(visible, ["!c", "!a", "!b"])).toEqual([]);
  });

  it("drops picked ids that aren't in the list when picking all", () => {
    expect(selectAllOrNone(visible, ["!gone", "!b"])).toEqual(["!b", "!a", "!c"]);
  });

  it("knows whether all are picked, so the button says Select All or Deselect All", () => {
    expect(allSelected(visible, [])).toBe(false);
    expect(allSelected(visible, ["!a", "!b"])).toBe(false);
    expect(allSelected(visible, ["!a", "!b", "!c"])).toBe(true);
    expect(allSelected(visible, ["!a", "!b", "!c", "!extra"])).toBe(true);
  });

  it("has nothing to pick in an empty or unselectable list", () => {
    expect(allSelected([], [])).toBe(false);
    expect(selectAllOrNone([], ["!a"])).toEqual([]);
    expect(allSelected([visible[1], visible[3]], ["!folder"])).toBe(false);
  });

  it("counts a chat listed twice once", () => {
    expect(selectAllOrNone([chat("!a"), chat("!a"), chat("!b")], [])).toEqual(["!a", "!b"]);
  });
});

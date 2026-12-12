import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatRow, SettingsChange } from "./core";

const calls: unknown[][] = [];
const changes: SettingsChange[] = [];
vi.mock("./core", () => ({
  core: {
    setRead: async (...a: unknown[]) => void calls.push(["setRead", ...a]),
    setPinned: async (...a: unknown[]) => void calls.push(["setPinned", ...a]),
    setMuted: async (...a: unknown[]) => void calls.push(["setMuted", ...a]),
    changeSettings: async (c: SettingsChange) => void changes.push(c),
  },
  errorText: String,
}));

import { chatMenuItems, toggleArchive, toggleMuted, togglePinned, toggleRead } from "./chatMenu";
import { SHORTCUT_HINTS } from "./chatShortcuts";
import type { MenuItem } from "./overlays";

const row = (extra: Partial<ChatRow> = {}): ChatRow =>
  ({
    id: "!a:x",
    roomId: "!a:x",
    mergedRoomIds: ["!b:x"],
    name: "Ana",
    invited: false,
    pinned: false,
    lowPriority: false,
    muted: false,
    unread: 0,
    mentions: 0,
    notifications: 0,
    markedUnread: false,
    archived: false,
    reminderAt: null,
    snoozed: false,
    folder: null,
    network: null,
    mergedNetworks: [],
    ...extra,
  }) as ChatRow;

beforeEach(() => {
  calls.length = 0;
  changes.length = 0;
});

describe("the actions the menu, the hover buttons and the shortcuts share", () => {
  it("marks read what has something new, unread what has not, in every merged room", () => {
    toggleRead(row({ unread: 2 }));
    toggleRead(row());
    expect(calls).toEqual([
      ["setRead", ["!a:x", "!b:x"], true],
      ["setRead", ["!a:x", "!b:x"], false],
    ]);
  });
  it("archives and unarchives", () => {
    toggleArchive(row());
    toggleArchive(row({ archived: true }));
    expect(changes).toEqual([
      { type: "archive", room: "!a:x", archived: true },
      { type: "archive", room: "!a:x", archived: false },
    ]);
  });
  it("pins and unpins", () => {
    togglePinned(row());
    togglePinned(row({ pinned: true }));
    expect(calls).toEqual([
      ["setPinned", ["!a:x", "!b:x"], true],
      ["setPinned", ["!a:x", "!b:x"], false],
    ]);
  });
  it("mutes for good, or unmutes", () => {
    toggleMuted(row());
    toggleMuted(row({ muted: true }));
    expect(calls).toEqual([
      ["setMuted", ["!a:x", "!b:x"], true, "always"],
      ["setMuted", ["!a:x", "!b:x"], false],
    ]);
  });
});

describe("the chat menu's submenus and hints", () => {
  const items = chatMenuItems(row({ unread: 1 }));
  const submenus = items.filter((i): i is Extract<MenuItem, { kind: "submenu" }> => i.kind === "submenu");
  const hints = Object.fromEntries(items.flatMap((i) => (i.kind === "item" || i.kind === "submenu") && i.hint ? [[i.label, i.hint]] : []));

  it("opens Mute, Add to folder, Remind me and Snooze beside the item", () => {
    expect(submenus.map((s) => s.label)).toEqual(["Mute", "Add to folder", "Remind me", "Snooze"]);
  });
  it("has no caption repeating the submenu's name", () => {
    for (const s of submenus) expect(s.items[0].kind).not.toBe("caption");
  });
  it("keeps … for items that open a dialog", () => {
    const snooze = submenus.find((s) => s.label === "Snooze")!;
    expect(snooze.items.some((i) => i.kind === "item" && i.label === "Pick a date and time…")).toBe(true);
  });
  it("shows the shortcuts at the right", () => {
    expect(hints).toEqual({
      "Mark as read": SHORTCUT_HINTS.toggleRead,
      Pin: SHORTCUT_HINTS.pin,
      Archive: SHORTCUT_HINTS.archive,
      Snooze: SHORTCUT_HINTS.snooze,
    });
    const mute = submenus.find((s) => s.label === "Mute")!;
    expect(mute.items.find((i) => i.kind === "item" && i.label === "Always")).toMatchObject({ hint: SHORTCUT_HINTS.mute });
  });
});

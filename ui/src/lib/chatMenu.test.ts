import { describe, expect, it } from "vitest";
import type { ChatRow } from "./core";
import { chatMenuItems, muteItems, reminderItems, snoozeItems } from "./chatMenu";
import type { MenuItem } from "./overlays";

const row = (extra: Partial<ChatRow> = {}): ChatRow => ({
  id: "!a:x",
  roomId: "!a:x",
  mergedRoomIds: [],
  name: "Ana",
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
  ...extra,
});

const labels = (items: MenuItem[]) => items.flatMap((i) => (i.kind === "item" || i.kind === "submenu" ? [i.label] : []));

describe("chat menu", () => {
  it("offers only accept and decline for an invite", () => {
    expect(labels(chatMenuItems(row({ invited: true })))).toEqual(["Accept", "Decline"]);
  });
  it("marks read when something is unread, else unread", () => {
    expect(labels(chatMenuItems(row({ unread: 2 })))).toContain("Mark as read");
    expect(labels(chatMenuItems(row({ markedUnread: true })))).toContain("Mark as read");
    expect(labels(chatMenuItems(row()))).toContain("Mark as unread");
  });
  it("is in the phone's groups, with a divider between each", () => {
    const groups: string[][] = [[]];
    for (const i of chatMenuItems(row({ unread: 1 }))) {
      if (i.kind === "separator") groups.push([]);
      else if (i.kind === "item" || i.kind === "submenu") groups[groups.length - 1].push(i.label);
    }
    expect(groups).toEqual([
      ["Select", "Mark as read", "Pin", "Mute"],
      ["Archive", "Low priority", "Add to folder", "Remind me", "Snooze", "Hide"],
      ["Rename for omnia…", "Change photo for omnia…", "Merge with another chat…", "Settings"],
      ["Report…", "Leave"],
    ]);
  });
  it("has no Report for a bridged chat", () => {
    expect(labels(chatMenuItems(row({ network: "whatsapp" })))).not.toContain("Report…");
    expect(labels(chatMenuItems(row({ mergedNetworks: ["signal"] })))).not.toContain("Report…");
  });
  it("shows only the read or unread that applies", () => {
    const l = labels(chatMenuItems(row({ unread: 3 })));
    expect(l).toContain("Mark as read");
    expect(l).not.toContain("Mark as unread");
  });
  it("offers the mute lengths from Mute", () => {
    expect(labels(muteItems(["!a:x"]))).toEqual(["For 1 hour", "For 8 hours", "For 1 week", "Always"]);
  });
  it("flips pin, mute, archive and low priority", () => {
    const plain = labels(chatMenuItems(row()));
    expect(plain).toEqual(expect.arrayContaining(["Pin", "Mute", "Archive", "Low priority", "Hide", "Leave"]));
    const set = labels(chatMenuItems(row({ pinned: true, muted: true, archived: true, lowPriority: true })));
    expect(set).toEqual(expect.arrayContaining(["Unpin", "Unmute", "Unarchive", "Remove from low priority"]));
  });
  it("leaves reset out when omnia has no name or photo of its own", () => {
    expect(labels(chatMenuItems(row()))).not.toContain("Reset name and photo");
  });
});

describe("reminder menu", () => {
  it("has the quick times, a picker, and clear only with a reminder set", () => {
    const now = new Date(2026, 10, 1, 9, 0).getTime();
    expect(labels(reminderItems(row(), now))).toEqual(["In 1 hour", "Tonight, 6 pm", "Tomorrow, 9 am", "Pick a date and time…"]);
    expect(labels(reminderItems(row({ reminderAt: now + 1 }), now))).toContain("Clear reminder");
  });
  it("has nothing to clear for a snooze, which the chat menu calls a snooze and not a reminder", () => {
    const now = new Date(2026, 10, 1, 9, 0).getTime();
    expect(labels(reminderItems(row({ reminderAt: now + 1, snoozed: true }), now))).not.toContain("Clear reminder");
    const menu = labels(chatMenuItems(row({ reminderAt: now + 3_600_000, snoozed: true })));
    expect(menu).toContain("Remind me");
    expect(menu).not.toContain("Change reminder");
    expect(menu.find((l) => l.startsWith("Snoozed until "))).toBeDefined();
    expect(menu).not.toContain("Snooze");
  });
});

describe("snooze menu", () => {
  it("has the quick times, a picker, and unsnooze only for a snoozed chat", () => {
    const now = new Date(2026, 10, 1, 9, 0).getTime();
    expect(labels(snoozeItems(row(), now))).toEqual(["In 1 hour", "Tonight, 6 pm", "Tomorrow, 9 am", "Pick a date and time…"]);
    expect(labels(snoozeItems(row({ reminderAt: now + 1, snoozed: true }), now))).toContain("Unsnooze");
    // A plain reminder is no snooze to undo.
    expect(labels(snoozeItems(row({ reminderAt: now + 1 }), now))).not.toContain("Unsnooze");
  });
});

import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatRow, CoreEvent } from "./core";

vi.mock("./core", () => ({
  core: { openRoom: vi.fn(async () => 7), closeRoom: vi.fn(async () => {}), setChatListView: vi.fn(async () => {}) },
  errorText: String,
}));

import { chatMenuItems as headerMenuItems } from "./headerMenu";
import { chatMenuItems } from "./chatMenu";
import {
  badgeNetwork,
  chatNetworks,
  isMerged,
  ownRoomsShown,
  readFlag,
  sendViaBarShown,
  scheduleRoom,
  sendViaChips,
  sendViaWarning,
  sendViaWarningTexts,
  warningKey,
  threadRoom,
  toggleSendViaBar,
  writeFlag,
  type SendVia,
} from "./merged";
import type { MenuItem } from "./overlays";
import { handleCoreEvent, openRoom, session } from "./session";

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

const sendVia: SendVia = {
  options: [
    { roomId: "!a:x", network: "whatsapp", name: "Ana" },
    { roomId: "!b:x", network: "signal", name: "Ana S" },
    { roomId: "!c:x", network: null, name: "Ana (matrix)" },
  ],
  selected: "!b:x",
  latestIncoming: "!a:x",
};

describe("send via bar", () => {
  it("shows only with 2 or more options, and when not hidden", () => {
    expect(sendViaBarShown(sendVia, true)).toBe(true);
    expect(sendViaBarShown(sendVia, false)).toBe(false);
    expect(sendViaBarShown(null, true)).toBe(false);
    expect(sendViaBarShown({ options: sendVia.options.slice(0, 1), selected: "!a:x", latestIncoming: null }, true)).toBe(false);
  });
  it("has a chip per option named by network, else by room, with the selected one marked", () => {
    expect(sendViaChips(sendVia)).toEqual([
      { roomId: "!a:x", network: "whatsapp", label: "WhatsApp", selected: false },
      { roomId: "!b:x", network: "signal", label: "Signal", selected: true },
      { roomId: "!c:x", network: null, label: "Ana (matrix)", selected: false },
    ]);
  });
});

describe("merged chat helpers", () => {
  it("lists the header's networks once each", () => {
    expect(chatNetworks(row({ network: "whatsapp", mergedNetworks: ["signal", "whatsapp"] }))).toEqual(["whatsapp", "signal"]);
    expect(chatNetworks(row({ network: null, mergedNetworks: ["signal"] }))).toEqual(["signal"]);
    expect(isMerged(row({ mergedRoomIds: ["!b:x"] }))).toBe(true);
    expect(isMerged(row())).toBe(false);
  });
  it("shows a message's badge only when its network is set and Show networks is on", () => {
    expect(badgeNetwork({ network: "signal" }, true)).toBe("signal");
    expect(badgeNetwork({ network: "signal" }, false)).toBeNull();
    expect(badgeNetwork({ network: null }, true)).toBeNull();
  });
  it("opens a thread in the message's room, else the open chat's", () => {
    expect(threadRoom({ roomId: "!b:x" }, "!a:x")).toBe("!b:x");
    expect(threadRoom({ roomId: null }, "!a:x")).toBe("!a:x");
    expect(threadRoom({ roomId: null }, null)).toBeNull();
  });
  it("lists the chat's own rooms in the picker only when it has 2 or more", () => {
    expect(ownRoomsShown({ rooms: [row()] })).toBe(false);
    expect(ownRoomsShown({ rooms: [row(), row({ roomId: "!b:x" })] })).toBe(true);
  });
});

describe("saved settings", () => {
  const store = () => {
    const data = new Map<string, string>();
    return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v) };
  };
  it("are on unless turned off, and survive broken storage", () => {
    const s = store();
    expect(readFlag("k", s)).toBe(true);
    writeFlag("k", false, s);
    expect(readFlag("k", s)).toBe(false);
    writeFlag("k", true, s);
    expect(readFlag("k", s)).toBe(true);
    const broken = {
      getItem: () => {
        throw new Error("no");
      },
      setItem: () => {
        throw new Error("no");
      },
    };
    expect(readFlag("k", broken)).toBe(true);
    expect(() => writeFlag("k", false, broken)).not.toThrow();
    expect(readFlag("k", null)).toBe(true);
  });
});

describe("menus", () => {
  it("offers merging in the list menu, and Unmerge only for a merged chat", () => {
    expect(labels(chatMenuItems(row()))).toContain("Merge with another chat…");
    expect(labels(chatMenuItems(row()))).not.toContain("Unmerge");
    expect(labels(chatMenuItems(row({ mergedRoomIds: ["!b:x"] })))).toEqual(expect.arrayContaining(["Merge with another chat…", "Unmerge"]));
    expect(labels(chatMenuItems(row({ invited: true })))).not.toContain("Merge with another chat…");
  });
  it("offers the Send via bar toggle in the open chat's menu for a merged chat only", () => {
    expect(labels(headerMenuItems(row()))).not.toContain("Hide Send via bar");
    expect(labels(headerMenuItems(row()))).toContain("Merge with another chat…");
    expect(labels(headerMenuItems(row({ mergedRoomIds: ["!b:x"] })))).toContain("Hide Send via bar");
    toggleSendViaBar();
    expect(labels(headerMenuItems(row({ mergedRoomIds: ["!b:x"] })))).toContain("Show Send via bar");
    toggleSendViaBar();
  });
  it("leaves merging out for a folder", () => {
    expect(labels(headerMenuItems(row({ folder: { id: "f", chatCount: 2, chats: [] } })))).not.toContain("Merge with another chat…");
  });
});

describe("sendVia events", () => {
  const event = (generation: number, selected: string): CoreEvent => ({ type: "sendVia", roomId: "!a:x", generation, options: sendVia.options, selected, latestIncoming: null });
  const timeline = (generation: number): CoreEvent => ({ type: "timeline", roomId: "!a:x", generation, diffs: [] });

  beforeEach(() => localStorage.clear());

  it("is kept for the open chat's generation, replaced when it changes, and dropped for others", async () => {
    await openRoom("!a:x");
    handleCoreEvent(timeline(7));
    expect(session.generation()).toBe(7);
    handleCoreEvent(event(6, "!a:x"));
    expect(session.sendVia()).toBeNull();
    handleCoreEvent(event(7, "!a:x"));
    expect(session.sendVia()?.selected).toBe("!a:x");
    handleCoreEvent(event(7, "!b:x"));
    expect(session.sendVia()?.selected).toBe("!b:x");
  });
  it("is cleared when another chat opens", async () => {
    await openRoom("!d:x");
    expect(session.sendVia()).toBeNull();
  });
});

describe("send via warning", () => {
  const instagram = { roomId: "!ig:x", network: "instagram" as const, name: "Leo" };
  const messenger = { roomId: "!fb:x", network: "meta" as const, name: "Leo" };
  const via = (selected: string, latestIncoming: string | null): SendVia => ({ options: [instagram, messenger], selected, latestIncoming });

  it("warns when sending on another network than theirs", () => {
    expect(sendViaWarning(via("!fb:x", "!ig:x"), "normal")).toEqual({ theirs: instagram, chosen: messenger });
  });

  it("doesn't warn when sending on their network", () => {
    expect(sendViaWarning(via("!ig:x", "!ig:x"), "normal")).toBeNull();
  });

  it("doesn't warn before an incoming message has loaded", () => {
    expect(sendViaWarning(via("!fb:x", null), "normal")).toBeNull();
  });

  it("doesn't warn when editing or replying", () => {
    expect(sendViaWarning(via("!fb:x", "!ig:x"), "edit")).toBeNull();
    expect(sendViaWarning(via("!fb:x", "!ig:x"), "reply")).toBeNull();
  });

  it("doesn't warn again for a pair sent anyway", () => {
    const warning = sendViaWarning(via("!fb:x", "!ig:x"), "normal")!;
    expect(sendViaWarning(via("!fb:x", "!ig:x"), "normal", new Set([warningKey(warning)]))).toBeNull();
  });

  it("asks in the phone's words", () => {
    const warning = sendViaWarning(via("!fb:x", "!ig:x"), "normal")!;
    expect(sendViaWarningTexts(warning)).toEqual({
      title: "Send on Messenger?",
      text: "Leo last messaged you on Instagram, but this message would go on Messenger.",
      switchTo: "Send via Instagram",
      anyway: "Send via Messenger anyway",
    });
  });
});

describe("scheduleRoom", () => {
  it("goes to the replied message's room, else the Send via room, else the open chat's", () => {
    expect(scheduleRoom("!r:x", { selected: "!s:x" }, "!o:x")).toBe("!r:x");
    expect(scheduleRoom(null, { selected: "!s:x" }, "!o:x")).toBe("!s:x");
    expect(scheduleRoom(null, null, "!o:x")).toBe("!o:x");
  });
});

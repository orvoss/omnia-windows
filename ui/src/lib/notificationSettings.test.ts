import { describe, expect, it } from "vitest";
import { DEFAULT_MODES, SOUNDS, bellIcon, bellLabel, levelOf, mutedChatSubtitle, mutedUntilOf, soundOptions, soundRows } from "./notificationSettings";

describe("notification settings", () => {
  it("reads each network's level, everything when unset or unknown", () => {
    const data = { networks: { whatsapp: "mentionsOnly", signal: "off", telegram: "loud" } };
    expect(levelOf(data, "whatsapp")).toBe("mentionsOnly");
    expect(levelOf(data, "signal")).toBe("off");
    expect(levelOf(data, "telegram")).toBe("all");
    expect(levelOf(undefined, "discord")).toBe("all");
  });

  it("lists networks with chats, then networks still set to something, then other chats and reminders", () => {
    const rows = soundRows(["telegram", "whatsapp"], { networks: { discord: "off" } }, { linkedin: "none" });
    expect(rows.map((r) => r.key)).toEqual(["whatsapp", "telegram", "discord", "linkedin", "matrix", "reminders"]);
    expect(rows[0]).toEqual({ key: "whatsapp", label: "WhatsApp", network: "whatsapp" });
    expect(rows.at(-2)?.network).toBeNull();
  });
});

describe("the bell", () => {
  it("is filled for every message, outlined for mentions and slashed for nothing", () => {
    expect(bellIcon("all")).toEqual({ icon: "bell", filled: true });
    expect(bellIcon("mentionsOnly")).toEqual({ icon: "bell", filled: false });
    expect(bellIcon("off")).toEqual({ icon: "mutedBell", filled: false });
  });

  it("says the level", () => {
    expect(bellLabel("Telegram", "all")).toBe("Telegram notifications: every message");
    expect(bellLabel("Telegram", "off")).toBe("Telegram notifications: nothing");
  });

  it("offers the three defaults for one-to-one and group chats", () => {
    expect(DEFAULT_MODES.map((m) => m.mode)).toEqual(["all", "mentions", "mute"]);
  });
  it("names the sounds for the computer", () => {
    const mac = soundOptions("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)");
    expect(mac.map((o) => o.label)).toEqual(["Default", "Chime", "Bell", "Ping", "Pop", "No sound"]);
    const win = soundOptions("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
    expect(win.map((o) => o.label)).toEqual(["Default", "Instant message", "Mail", "Reminder", "Text message", "No sound"]);
    expect(SOUNDS.map((o) => o.sound)).toEqual(["default", "im", "mail", "reminder", "sms", "none"]);
  });
});

describe("muted chats' end times", () => {
  const now = new Date(2026, 9, 18, 12, 0).getTime();
  const at = (d: number, h: number, m: number) => new Date(2026, 9, d, h, m).getTime();

  it("says when a timed mute ends today, with just the time", () => {
    expect(mutedChatSubtitle("!a", { rooms: { "!a": at(18, 18, 30) } }, now)).toBe("Muted until 18:30");
  });

  it("adds the date when it ends another day", () => {
    expect(mutedChatSubtitle("!a", { rooms: { "!a": at(25, 15, 0) } }, now)).toBe("Muted until 25/10/26, 15:00");
  });

  it("just says Muted when the chat has no timed mute, or it's over", () => {
    expect(mutedChatSubtitle("!a", undefined, now)).toBe("Muted");
    expect(mutedChatSubtitle("!a", {}, now)).toBe("Muted");
    expect(mutedChatSubtitle("!a", { rooms: { "!b": at(18, 18, 0) } }, now)).toBe("Muted");
    expect(mutedChatSubtitle("!a", { rooms: { "!a": at(18, 11, 0) } }, now)).toBe("Muted");
    expect(mutedChatSubtitle("!a", { rooms: { "!a": now } }, now)).toBe("Muted");
  });

  it("ignores an end that isn't a time", () => {
    expect(mutedUntilOf({ rooms: { "!a": "soon" } }, "!a", now)).toBeNull();
    expect(mutedUntilOf({ rooms: { "!a": NaN } }, "!a", now)).toBeNull();
    expect(mutedUntilOf("nope", "!a", now)).toBeNull();
    expect(mutedUntilOf({ rooms: { "!a": at(18, 13, 0) } }, "!a", now)).toBe(at(18, 13, 0));
  });
});

import { describe, expect, it } from "vitest";
import { formatMuteEnd, MUTE_DURATIONS, mutedUntil } from "./mutes";

describe("mute ends", () => {
  it("show just the time today and the date later", () => {
    const noon = new Date(2026, 10, 14, 12, 0).getTime();
    expect(formatMuteEnd(new Date(2026, 10, 14, 18, 30).getTime(), noon)).toBe("18:30");
    expect(formatMuteEnd(new Date(2026, 10, 17, 15, 0).getTime(), noon)).toBe("17/11/26, 15:00");
  });
  it("are only for a muted chat", () => {
    expect(mutedUntil({ roomId: "!a:x", mergedRoomIds: [], muted: false })).toBeNull();
    expect(mutedUntil({ roomId: "!a:x", mergedRoomIds: [], muted: true })).toBeNull();
  });
  it("offer an hour, 8 hours, a week and always", () => {
    expect(MUTE_DURATIONS.map((d) => d.duration)).toEqual(["oneHour", "eightHours", "oneWeek", "always"]);
  });
});

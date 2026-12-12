import { describe, expect, it } from "vitest";
import { needsThisPc, quickTimes, scheduledCountText, scheduledFor, scheduledTime, type ScheduledMessage } from "./sendLater";

const message = (id: string, roomId: string, at: number, delayId: string | null = null): ScheduledMessage => ({ id, roomId, body: id, at, replyTo: null, delayId });

describe("quick times", () => {
  it("are in 1 hour, in 3 hours, tomorrow at 9:00 and next Monday at 9:00", () => {
    // Saturday 2026-10-31 15:30
    const now = new Date(2026, 9, 31, 15, 30).getTime();
    const times = quickTimes(now);
    expect(times.map((t) => t.label)).toEqual(["In 1 hour", "In 3 hours", "Tomorrow at 9:00", "Next Monday at 9:00"]);
    expect(times[0].at).toBe(now + 3_600_000);
    expect(times[1].at).toBe(now + 3 * 3_600_000);
    expect(times[2].at).toBe(new Date(2026, 10, 1, 9).getTime());
    expect(times[3].at).toBe(new Date(2026, 10, 2, 9).getTime());
  });

  it("never gives today for Monday: a Monday morning gets the Monday after", () => {
    const monday = new Date(2026, 10, 2, 8, 0).getTime();
    expect(quickTimes(monday)[3].at).toBe(new Date(2026, 10, 9, 9).getTime());
    // Just after midnight there is still a tomorrow.
    const lateNight = new Date(2026, 10, 1, 0, 5).getTime();
    expect(quickTimes(lateNight)[2].at).toBe(new Date(2026, 10, 2, 9).getTime());
  });

  it("go over a month's end", () => {
    const now = new Date(2026, 11, 31, 23, 0).getTime();
    expect(quickTimes(now)[2].at).toBe(new Date(2027, 0, 1, 9).getTime());
  });
});

describe("a chat's scheduled messages", () => {
  const all = [message("late", "!a", 30), message("other", "!b", 5), message("soon", "!a", 10), message("merged", "!c", 20)];

  it("are its rooms' messages, soonest first", () => {
    expect(scheduledFor(all, ["!a"]).map((m) => m.id)).toEqual(["soon", "late"]);
    expect(scheduledFor(all, ["!a", "!c"]).map((m) => m.id)).toEqual(["soon", "merged", "late"]);
    expect(scheduledFor(all, ["!z"])).toEqual([]);
  });

  it("are counted in plain English", () => {
    expect(scheduledCountText(1)).toBe("1 scheduled message");
    expect(scheduledCountText(3)).toBe("3 scheduled messages");
  });

  it("need the PC to be on only when the server doesn't hold them", () => {
    expect(needsThisPc([message("a", "!a", 1, "d1")])).toBe(false);
    expect(needsThisPc([message("a", "!a", 1, "d1"), message("b", "!a", 2)])).toBe(true);
    expect(needsThisPc([])).toBe(false);
  });
});

describe("scheduledTime", () => {
  const now = new Date(2026, 10, 1, 12, 0).getTime();
  it("says today and tomorrow, else the date", () => {
    expect(scheduledTime(new Date(2026, 10, 1, 18, 0).getTime(), now)).toMatch(/^Today, .*6:00/);
    expect(scheduledTime(new Date(2026, 10, 2, 9, 0).getTime(), now)).toMatch(/^Tomorrow, .*9:00/);
    expect(scheduledTime(new Date(2026, 10, 9, 9, 0).getTime(), now)).toMatch(/9.*, .*9:00/);
    expect(scheduledTime(new Date(2027, 0, 9, 9, 0).getTime(), now)).toContain("2027");
  });
});

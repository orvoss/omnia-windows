import { describe, expect, it } from "vitest";
import { avatarHue, badgeText, clock, dayLabel, dividerLabel, initials, letterColours, listTime, reminderTime } from "./format";

const now = new Date(2026, 10, 1, 15, 30).getTime();

describe("listTime", () => {
  it("shows yesterday and weekdays", () => {
    expect(listTime(new Date(2026, 9, 31, 23, 0).getTime(), now)).toBe("Yesterday");
    expect(listTime(new Date(2026, 9, 28, 9, 0).getTime(), now)).not.toMatch(/\d/);
  });
});

describe("dayLabel", () => {
  it("names today and yesterday", () => {
    expect(dayLabel(new Date(2026, 10, 1, 0, 1).getTime(), now)).toBe("Today");
    expect(dayLabel(new Date(2026, 9, 31, 12, 0).getTime(), now)).toBe("Yesterday");
  });
});

describe("dividerLabel", () => {
  it("gives a new day its first message's time, and a gap just the time", () => {
    const at = new Date(2026, 9, 31, 21, 15).getTime();
    expect(dividerLabel({ timestamp: at }, now)).toBe(`Yesterday · ${clock(at)}`);
    expect(dividerLabel({ timestamp: at, timeGap: true }, now)).toBe(clock(at));
  });
});

describe("initials", () => {
  it("takes the first and last words", () => {
    expect(initials("Alex Rivera")).toBe("AR");
    expect(initials("ana maria de souza")).toBe("AS");
    expect(initials("omnia")).toBe("O");
    expect(initials("🎉🎉")).toBe("#");
  });
});

describe("avatarHue", () => {
  it("is steady per id", () => {
    expect(avatarHue("!a:x")).toBe(avatarHue("!a:x"));
    expect(avatarHue("!a:x")).toBeLessThan(360);
  });
});

describe("badgeText", () => {
  it("prefers mentions and caps at 99+", () => {
    expect(badgeText(5, 2)).toBe("2");
    expect(badgeText(150, 0)).toBe("99+");
    expect(badgeText(0, 0)).toBe("");
  });
});

describe("reminderTime", () => {
  it("shows the clock today and names tomorrow", () => {
    const today = reminderTime(new Date(2026, 10, 1, 18, 0).getTime(), now);
    expect(today).toMatch(/6:00/);
    expect(today).not.toMatch(/Tomorrow/);
    expect(reminderTime(new Date(2026, 10, 2, 9, 0).getTime(), now)).toMatch(/^Tomorrow, .*9:00/);
  });

  it("adds the date further out", () => {
    expect(reminderTime(new Date(2026, 10, 9, 9, 0).getTime(), now)).toMatch(/9.*, .*9:00/);
  });
});

import { windowTitle } from "./format";

describe("windowTitle", () => {
  it("shows the unread total when there is one", () => {
    expect(windowTitle(0)).toBe("omnia");
    expect(windowTitle(7)).toBe("omnia (7)");
    expect(windowTitle(1500)).toBe("omnia (999+)");
  });
});

describe("letterColours", () => {
  const lightness = (css: string) => Number(/(\d+)%\)$/.exec(css)![1]);
  it("is a mid tint with a white letter in light mode", () => {
    const c = letterColours("!a:x", true);
    expect(c.color).toBe("#fff");
    expect(lightness(c.background)).toBeLessThan(50);
  });
  it("is the bright tint with a dark letter in dark mode, of the same hue", () => {
    const light = letterColours("!a:x", true);
    const dark = letterColours("!a:x", false);
    expect(lightness(dark.background)).toBeGreaterThan(70);
    expect(lightness(dark.color)).toBeLessThan(25);
    expect(dark.background.split(" ")[0]).toBe(light.background.split(" ")[0]);
  });
});

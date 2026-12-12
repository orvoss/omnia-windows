import { describe, expect, it } from "vitest";
import { SETTINGS_GROUPS, appearanceSummary, computerSummary, notificationsSummary, reactionsSummary, translationSummary } from "./settingsRows";

describe("settings rows", () => {
  const rows = SETTINGS_GROUPS.flat();

  it("gives no two rows the same colour, so no two nearby ones", () => {
    const colours = rows.map((r) => r.color);
    expect(new Set(colours).size).toBe(colours.length);
  });

  it("titles the rows in Title Case", () => {
    expect(rows.map((r) => r.title)).toEqual(["Notifications", "Appearance", "Translation", "Ad Blocking", "Reactions and Writing", "This Computer", "Account", "About omnia"]);
  });

  it("gives every row an icon and a title, and each kind once", () => {
    expect(rows.every((r) => r.icon && r.title)).toBe(true);
    expect(new Set(rows.map((r) => r.kind)).size).toBe(rows.length);
  });

  it("summarises notifications", () => {
    expect(notificationsSummary(false, 3)).toBe("Off");
    expect(notificationsSummary(true, 0)).toBe("On · every message");
    expect(notificationsSummary(true, 1)).toBe("On · 1 network set quieter");
    expect(notificationsSummary(true, 4)).toBe("On · 4 networks set quieter");
  });

  it("summarises appearance by the colour theme, else the light or dark choice", () => {
    expect(appearanceSummary("Dark", null)).toBe("Dark");
    expect(appearanceSummary("Dark", { name: "Dracula", type: "dark" })).toBe("Dracula · dark");
    expect(appearanceSummary("Like Windows", { name: "Grove", type: "light", dark: {} })).toBe("Grove · like windows");
  });

  it("keeps every summary to one short line", () => {
    const all = [
      notificationsSummary(true, 12),
      translationSummary(true),
      translationSummary(false),
      computerSummary({ startWithComputer: true, closeToTray: true }),
      computerSummary({ startWithComputer: false, closeToTray: false }),
      reactionsSummary(6, true),
    ];
    for (const text of all) {
      expect(text.length).toBeLessThan(50);
      expect(text).not.toContain("\n");
    }
    expect(computerSummary({ startWithComputer: true, closeToTray: false })).toBe("Starts with the computer");
    expect(reactionsSummary(1, false)).toBe("1 favourite · formatting button off");
  });
});

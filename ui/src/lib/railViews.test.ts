import { describe, expect, it } from "vitest";
import {
  DEFAULT_ORDER,
  OFF_BY_DEFAULT,
  fromAccountViewId,
  movedRailView,
  parseHiddenViews,
  resolveRailViews,
  toAccountViewId,
  toggledRailView,
} from "./railViews";

describe("the views on the rail", () => {
  it("starts with Inbox, Archive and Reminders on a rail nobody has chosen yet", () => {
    expect([...parseHiddenViews(null)]).toEqual([...OFF_BY_DEFAULT]);
  });

  it("keeps Hidden on for someone who chose their rail without taking it off", () => {
    expect([...parseHiddenViews('["archive"]')]).toEqual(["archive"]);
    expect([...parseHiddenViews("[]")]).toEqual([]);
  });

  it("never takes the inbox off, and ignores a broken setting", () => {
    expect([...parseHiddenViews('["inbox","codes"]')]).toEqual(["codes"]);
    expect([...parseHiddenViews("{not json")]).toEqual([...OFF_BY_DEFAULT]);
  });

  it("maps desktop View names to and from bottom_bar account-data IDs", () => {
    expect(toAccountViewId("sendLater")).toBe("send_later");
    expect(toAccountViewId("lowPriority")).toBe("low_priority");
    expect(fromAccountViewId("send_later")).toBe("sendLater");
    expect(fromAccountViewId("low_priority")).toBe("lowPriority");
    expect(fromAccountViewId("f:work")).toBeNull();
    expect(fromAccountViewId("unreplied")).toBeNull();
  });

  it("falls back to localStorage hidden views when synced bottom_bar has no views yet", () => {
    expect(resolveRailViews(null, parseHiddenViews(null))).toEqual(["inbox", "archive", "reminders"]);
    expect(resolveRailViews(undefined, parseHiddenViews('["archive","codes"]'))).toEqual(
      DEFAULT_ORDER.filter((v) => v !== "archive" && v !== "codes"),
    );
  });

  it("uses synced bottom_bar order, skips unknown IDs and duplicates, and always keeps inbox", () => {
    expect(
      resolveRailViews(
        ["reminders", "f:work", "low_priority", "reminders", "unreplied", "send_later"],
        new Set(["reminders"]),
      ),
    ).toEqual(["inbox", "reminders", "lowPriority", "sendLater"]);

    expect(resolveRailViews(["archive", "inbox", "people"], new Set())).toEqual([
      "archive",
      "inbox",
      "people",
    ]);
  });

  it("toggles and reorders rail views cleanly", () => {
    expect(toggledRailView(["inbox", "archive"], "reminders", true)).toEqual([
      "inbox",
      "archive",
      "reminders",
    ]);
    expect(toggledRailView(["inbox", "archive"], "archive", false)).toEqual(["inbox"]);
    expect(toggledRailView(["inbox", "archive"], "inbox", false)).toEqual(["inbox", "archive"]);
    expect(movedRailView(["inbox", "archive", "reminders"], "reminders", "inbox")).toEqual([
      "reminders",
      "inbox",
      "archive",
    ]);
  });
});

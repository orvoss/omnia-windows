import { describe, expect, it } from "vitest";
import { lastSeenText } from "./AccountSettings";

describe("sessions", () => {
  it("says when and where a session was last online", () => {
    const now = new Date(2026, 10, 4, 18, 0).getTime();
    expect(lastSeenText({ current: true, lastSeenAt: now, lastSeenIp: "1.2.3.4" }, now)).toBe("This computer");
    expect(lastSeenText({ current: false, lastSeenAt: null, lastSeenIp: null }, now)).toBe("Not seen lately");
    expect(lastSeenText({ current: false, lastSeenAt: now - 60_000, lastSeenIp: "100.64.0.3" }, now)).toMatch(/^Last online .+ from 100\.64\.0\.3$/);
  });
});

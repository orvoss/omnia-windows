import { describe, expect, it } from "vitest";
import { isUnderway } from "./DeviceVerification";

describe("device verification", () => {
  it("cancels on close only while it's going", () => {
    expect(isUnderway({ type: "waiting" })).toBe(true);
    expect(isUnderway({ type: "emojis", emojis: [] })).toBe(true);
    expect(isUnderway({ type: "done" })).toBe(false);
    expect(isUnderway({ type: "cancelled", reason: "x" })).toBe(false);
  });
});

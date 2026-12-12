import { describe, expect, it } from "vitest";
import { reasonText } from "./AdBlockingSettings";

describe("ad blocking", () => {
  it("says why each ad was hidden, like the phone", () => {
    expect(reasonText({ type: "marked", marker: "реклама + инн" })).toBe('Marked "реклама + инн"');
    expect(reasonText({ type: "reported" })).toBe("You reported it");
    expect(reasonText({ type: "likeReported" })).toBe("Like an ad you reported");
    expect(reasonText({ type: "reportedLink", link: "t.me/coolvpnbot" })).toBe("Links to t.me/coolvpnbot");
  });
});

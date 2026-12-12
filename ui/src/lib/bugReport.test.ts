import { describe, expect, it } from "vitest";
import { crashSummary, openBugReport, report, closeBugReport } from "./bugReport";

describe("bug reports", () => {
  it("sums a crash up by its first line", () => {
    expect(crashSummary("\npanicked at core/src/x.rs:1:2:\nboom\n\nbacktrace")).toBe("panicked at core/src/x.rs:1:2:");
    expect(crashSummary("x".repeat(300))).toHaveLength(200);
  });
  it("opens with the crash it reports, and closes", () => {
    openBugReport("panicked");
    expect(report()).toEqual({ crash: "panicked" });
    closeBugReport();
    expect(report()).toBeNull();
    openBugReport();
    expect(report()).toEqual({ crash: null });
  });
});

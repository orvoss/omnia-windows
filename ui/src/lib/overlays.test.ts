import { describe, expect, it } from "vitest";
import { escapeTarget, overlayOpen } from "./overlays";

describe("what Esc closes", () => {
  const none = { overlay: false, selecting: false, pane: false };

  it("leaves an overlay's Esc to the overlay, whatever is under it", () => {
    expect(escapeTarget({ overlay: true, selecting: true, pane: true })).toBe("overlay");
    expect(escapeTarget({ ...none, overlay: true })).toBe("overlay");
  });
  it("ends selecting chats before it closes the side pane", () => {
    expect(escapeTarget({ ...none, selecting: true, pane: true })).toBe("selection");
    expect(escapeTarget({ ...none, selecting: true })).toBe("selection");
  });
  it("closes the side pane when it's the only layer", () => {
    expect(escapeTarget({ ...none, pane: true })).toBe("pane");
  });
  it("has nothing to close with nothing open", () => {
    expect(escapeTarget(none)).toBeNull();
  });
});

describe("overlays", () => {
  it("are open when the caller says one is (the viewer, search)", () => {
    expect(overlayOpen({ viewer: true })).toBe(true);
    expect(overlayOpen({ search: true })).toBe(true);
  });
  it("are closed with nothing open", () => {
    expect(overlayOpen()).toBe(false);
  });
});

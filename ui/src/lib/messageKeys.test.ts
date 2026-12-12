import { describe, expect, it } from "vitest";
import type { MessageActions } from "./core";
import { barActions, isMessageKey, isTyping, keyTitle, messageKeyAction } from "./messageKeys";
import { HEADER_PANELS, isPanelOpen, panelTitle } from "./headerPanels";
import { anchorOf, popoverPosition } from "./reactPopover";

const actions = (over: Partial<MessageActions> = {}): MessageActions => ({
  reply: true, thread: true, edit: true, remove: true, react: true, allowedReactions: null, copy: true, copyLink: true,
  endPoll: false, retry: false, cancel: false, viewSource: true, pin: true, unpin: false, forward: true, report: false, reportAd: false,
  ...over,
});
const press = (key: string, over: Partial<KeyboardEvent> = {}) => ({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...over });
const mine = { own: true, eventId: "$a" };
const theirs = { own: false, eventId: "$b" };

describe("message keys", () => {
  it("maps each key to its action", () => {
    expect(messageKeyAction(press("r"), mine, actions(), false)).toBe("reply");
    expect(messageKeyAction(press("R"), mine, actions(), false)).toBe("reply");
    expect(messageKeyAction(press("e"), mine, actions(), false)).toBe("edit");
    expect(messageKeyAction(press("f"), mine, actions(), false)).toBe("forward");
    expect(messageKeyAction(press("t"), mine, actions(), false)).toBe("thread");
    expect(messageKeyAction(press("c"), mine, actions(), false)).toBe("copy");
    expect(messageKeyAction(press("Delete"), mine, actions(), false)).toBe("remove");
  });
  it("does nothing for other keys or with a modifier", () => {
    expect(messageKeyAction(press("x"), mine, actions(), false)).toBeNull();
    expect(messageKeyAction(press("c", { ctrlKey: true }), mine, actions(), false)).toBeNull();
    expect(messageKeyAction(press("r", { altKey: true }), mine, actions(), false)).toBeNull();
    expect(messageKeyAction(press("f", { shiftKey: true }), mine, actions(), false)).toBeNull();
    expect(isMessageKey(press("c", { metaKey: true }), false)).toBe(false);
  });
  it("only does what the message allows", () => {
    expect(messageKeyAction(press("e"), theirs, actions(), false)).toBeNull();
    expect(messageKeyAction(press("e"), mine, actions({ edit: false }), false)).toBeNull();
    expect(messageKeyAction(press("f"), mine, actions({ forward: false }), false)).toBeNull();
    expect(messageKeyAction(press("Delete"), theirs, actions({ remove: false }), false)).toBeNull();
    expect(messageKeyAction(press("t"), mine, actions({ thread: false }), false)).toBeNull();
    expect(messageKeyAction(press("r"), { own: true, eventId: null }, actions(), false)).toBeNull();
  });
  it("leaves reply, edit and thread out of the thread pane", () => {
    expect(messageKeyAction(press("r"), mine, actions(), true)).toBeNull();
    expect(messageKeyAction(press("e"), mine, actions(), true)).toBeNull();
    expect(messageKeyAction(press("t"), mine, actions(), true)).toBeNull();
    expect(messageKeyAction(press("f"), mine, actions(), true)).toBe("forward");
    expect(messageKeyAction(press("c"), mine, actions(), true)).toBe("copy");
  });
  it("is not for typing", () => {
    expect(isTyping({ tagName: "TEXTAREA" })).toBe(true);
    expect(isTyping({ tagName: "input" })).toBe(true);
    expect(isTyping({ tagName: "DIV", isContentEditable: true })).toBe(true);
    expect(isTyping({ tagName: "BUTTON" })).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
  it("names the keys in the tooltips", () => {
    expect(keyTitle("Reply", "reply")).toBe("Reply (R)");
    expect(keyTitle("Forward", "forward")).toBe("Forward (F)");
    expect(keyTitle("Quote", "quote")).toBe("Quote");
  });
});

describe("hover bar buttons", () => {
  it("shows edit for own messages when allowed", () => {
    expect(barActions(mine, actions(), false)).toEqual({ reply: true, edit: true, forward: true, thread: true });
    expect(barActions(theirs, actions(), false).edit).toBe(false);
    expect(barActions(mine, actions({ edit: false }), false).edit).toBe(false);
  });
  it("shows only reply until the core has answered", () => {
    expect(barActions(mine, null, false)).toEqual({ reply: true, edit: false, forward: false, thread: false });
  });
  it("has no reply, edit or thread in a thread pane", () => {
    expect(barActions(mine, actions(), true)).toEqual({ reply: false, edit: false, forward: true, thread: false });
  });
});

describe("header panels", () => {
  it("are search, pinned, threads and details, with Ctrl+F on search", () => {
    expect(HEADER_PANELS.map((p) => p.kind)).toEqual(["search", "pinned", "threads", "details"]);
    expect(panelTitle(HEADER_PANELS[0])).toBe("Search (Ctrl+F)");
    expect(panelTitle(HEADER_PANELS[1])).toBe("Pinned messages");
  });
  it("looks pressed when its panel shows", () => {
    expect(isPanelOpen(HEADER_PANELS[1], { kind: "pinned" })).toBe(true);
    expect(isPanelOpen(HEADER_PANELS[1], { kind: "threads" })).toBe(false);
    expect(isPanelOpen(HEADER_PANELS[1], null)).toBe(false);
  });
});

describe("react popover position", () => {
  const view = { width: 1000, height: 800 };
  const size = { width: 250, height: 50 };
  it("goes under the button", () => {
    expect(popoverPosition(anchorOf({ left: 100, top: 100, right: 130, bottom: 130 }), size, view)).toEqual({ left: 100, top: 134 });
  });
  it("goes above when there is no room below", () => {
    expect(popoverPosition({ left: 100, top: 760, right: 130, bottom: 790 }, size, view)).toEqual({ left: 100, top: 706 });
  });
  it("stays inside the window sideways", () => {
    expect(popoverPosition({ left: 950, top: 100, right: 980, bottom: 130 }, size, view).left).toBe(742);
    expect(popoverPosition({ left: -20, top: 100, right: 10, bottom: 130 }, size, view).left).toBe(8);
  });
});

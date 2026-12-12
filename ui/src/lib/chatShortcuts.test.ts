import { describe, expect, it } from "vitest";
import {
  chatBracketKey,
  chatShortcut,
  isChatStepKey,
  isTyping,
  itemAt,
  menuChatShortcut,
  menuChatStep,
  menuViewIndex,
  moveFocus,
  railViewKey,
} from "./chatShortcuts";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }> = {}) => ({
  key: k,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  ...mods,
});

describe("chat shortcuts", () => {
  it("knows the five", () => {
    expect(chatShortcut(key("A", { ctrlKey: true, shiftKey: true }))).toBe("archive");
    expect(chatShortcut(key("u", { ctrlKey: true }))).toBe("toggleRead");
    expect(chatShortcut(key("P", { ctrlKey: true, shiftKey: true }))).toBe("pin");
    expect(chatShortcut(key("M", { ctrlKey: true, shiftKey: true }))).toBe("mute");
    expect(chatShortcut(key("S", { ctrlKey: true, shiftKey: true }))).toBe("snooze");
  });
  it("takes Cmd for Ctrl, and a capital letter from Caps Lock", () => {
    expect(chatShortcut(key("U", { metaKey: true }))).toBe("toggleRead");
  });
  it("leaves the keys other shortcuts have", () => {
    // Ctrl+K, Ctrl+F, Ctrl+Shift+F, Ctrl+Shift+I, the composer's Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+Shift+X, Ctrl+Shift+K.
    for (const k of ["k", "f", "b", "i", "e"]) expect(chatShortcut(key(k, { ctrlKey: true }))).toBeNull();
    for (const k of ["F", "I", "X", "K", "N", "T"]) expect(chatShortcut(key(k, { ctrlKey: true, shiftKey: true }))).toBeNull();
  });
  it("needs Ctrl, and no Alt", () => {
    expect(chatShortcut(key("u"))).toBeNull();
    expect(chatShortcut(key("A", { shiftKey: true }))).toBeNull();
    expect(chatShortcut(key("u", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(chatShortcut(key("U", { ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(chatShortcut(key("a", { ctrlKey: true }))).toBeNull();
  });
});

describe("the Go menu", () => {
  it("maps its actions to the chat shortcuts", () => {
    expect(menuChatShortcut("archive")).toBe("archive");
    expect(menuChatShortcut("mute")).toBe("mute");
    expect(menuChatShortcut("mark-unread")).toBe("toggleRead");
    expect(menuChatShortcut("settings")).toBeNull();
    expect(menuChatShortcut("go-view-1")).toBeNull();
  });
  it("steps to the previous or next chat", () => {
    expect(menuChatStep("prev-chat")).toBe(-1);
    expect(menuChatStep("next-chat")).toBe(1);
    expect(menuChatStep("archive")).toBeNull();
  });
  it("numbers the rail's views from one", () => {
    expect(menuViewIndex("go-view-1")).toBe(0);
    expect(menuViewIndex("go-view-9")).toBe(8);
    expect(menuViewIndex("go-view-0")).toBeNull();
    expect(menuViewIndex("go-view-10")).toBeNull();
    expect(menuViewIndex("go-view-")).toBeNull();
    expect(menuViewIndex("zoom-in")).toBeNull();
  });
});

describe("Ctrl/Cmd+[ and ]", () => {
  it("step back and forward, with Cmd for Ctrl", () => {
    expect(chatBracketKey(key("[", { ctrlKey: true }))).toBe(-1);
    expect(chatBracketKey(key("]", { metaKey: true }))).toBe(1);
  });
  it("go by the physical key when the layout's character differs", () => {
    expect(chatBracketKey({ ...key("å", { metaKey: true }), code: "BracketLeft" })).toBe(-1);
    expect(chatBracketKey({ ...key("¨", { metaKey: true }), code: "BracketRight" })).toBe(1);
  });
  it("need Ctrl or Cmd, and no Alt or Shift", () => {
    expect(chatBracketKey(key("["))).toBeNull();
    expect(chatBracketKey(key("[", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(chatBracketKey(key("]", { ctrlKey: true, shiftKey: true }))).toBeNull();
    expect(chatBracketKey(key("a", { ctrlKey: true }))).toBeNull();
  });
});

describe("Ctrl/Cmd+1 to 9", () => {
  it("pick the rail's first to ninth view", () => {
    expect(railViewKey(key("1", { ctrlKey: true }))).toBe(0);
    expect(railViewKey(key("5", { metaKey: true }))).toBe(4);
    expect(railViewKey(key("9", { ctrlKey: true }))).toBe(8);
  });
  it("leave 0, other keys and other modifiers", () => {
    expect(railViewKey(key("0", { ctrlKey: true }))).toBeNull();
    expect(railViewKey(key("a", { ctrlKey: true }))).toBeNull();
    expect(railViewKey(key("1"))).toBeNull();
    expect(railViewKey(key("1", { ctrlKey: true, altKey: true }))).toBeNull();
    expect(railViewKey(key("1", { ctrlKey: true, shiftKey: true }))).toBeNull();
  });
  it("find nothing past the last view", () => {
    expect(itemAt(["inbox", "archive"], 1)).toBe("archive");
    expect(itemAt(["inbox", "archive"], 2)).toBeNull();
    expect(itemAt([], 0)).toBeNull();
    expect(itemAt(["inbox"], -1)).toBeNull();
  });
});

describe("typing", () => {
  it("is in a text field, a text area, a select or editable text", () => {
    expect(isTyping({ tagName: "INPUT" } as unknown as EventTarget)).toBe(true);
    expect(isTyping({ tagName: "TEXTAREA" } as unknown as EventTarget)).toBe(true);
    expect(isTyping({ tagName: "DIV", isContentEditable: true } as unknown as EventTarget)).toBe(true);
  });
  it("is not on a button, the list or nothing", () => {
    expect(isTyping({ tagName: "BUTTON" } as unknown as EventTarget)).toBe(false);
    expect(isTyping({ tagName: "DIV", isContentEditable: false } as unknown as EventTarget)).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});

describe("moving the ring", () => {
  const ids = ["a", "b", "c"];
  it("steps and stops at the ends", () => {
    expect(moveFocus(ids, "a", 1)).toBe("b");
    expect(moveFocus(ids, "c", 1)).toBe("c");
    expect(moveFocus(ids, "a", -1)).toBe("a");
    expect(moveFocus(ids, "c", -1)).toBe("b");
  });
  it("starts at the first going down and the last going up", () => {
    expect(moveFocus(ids, null, 1)).toBe("a");
    expect(moveFocus(ids, null, -1)).toBe("c");
    expect(moveFocus(ids, "gone", 1)).toBe("a");
  });
  it("has nowhere to go in an empty list", () => {
    expect(moveFocus([], null, 1)).toBeNull();
  });
});

describe("Alt+Up/Down between chats", () => {
  const press = (k: string, target: EventTarget | null, mods: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }> = { altKey: true }) => ({
    ...key(k, mods),
    target,
  });
  const field = { tagName: "TEXTAREA" } as unknown as EventTarget;
  const editor = { tagName: "DIV", isContentEditable: true } as unknown as EventTarget;
  const body = { tagName: "BODY" } as unknown as EventTarget;

  it("steps on Windows and Linux even while typing", () => {
    expect(isChatStepKey(press("ArrowUp", field), false)).toBe(true);
    expect(isChatStepKey(press("ArrowDown", editor), false)).toBe(true);
    expect(isChatStepKey(press("ArrowDown", body), false)).toBe(true);
  });
  it("leaves ⌥↑/⌥↓ to a text field on macOS", () => {
    expect(isChatStepKey(press("ArrowUp", field), true)).toBe(false);
    expect(isChatStepKey(press("ArrowDown", editor), true)).toBe(false);
    expect(isChatStepKey(press("ArrowDown", body), true)).toBe(true);
    expect(isChatStepKey(press("ArrowUp", null), true)).toBe(true);
  });
  it("needs Alt alone with Up or Down", () => {
    expect(isChatStepKey(press("ArrowUp", body, {}), false)).toBe(false);
    expect(isChatStepKey(press("ArrowUp", body, { altKey: true, shiftKey: true }), false)).toBe(false);
    expect(isChatStepKey(press("ArrowUp", body, { altKey: true, metaKey: true }), true)).toBe(false);
    expect(isChatStepKey(press("ArrowLeft", body), false)).toBe(false);
  });
});

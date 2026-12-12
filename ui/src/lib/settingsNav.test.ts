import { describe, expect, it } from "vitest";
import { closeSettings, escapeAction, isOpenSettingsKey, isSettingsFindKey, openSettings, rememberSection, settingsKeyAction, settingsOpen, settingsSection } from "./settingsNav";

const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {}) => ({
  key: k,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("Ctrl+, and Ctrl+F", () => {
  it("opens Settings with Ctrl+, (Cmd+, too) and not with other keys", () => {
    expect(isOpenSettingsKey(key(",", { ctrlKey: true }))).toBe(true);
    expect(isOpenSettingsKey(key(",", { metaKey: true }))).toBe(true);
    expect(isOpenSettingsKey(key(","))).toBe(false);
    expect(isOpenSettingsKey(key(",", { ctrlKey: true, altKey: true }))).toBe(false);
    expect(isOpenSettingsKey(key(".", { ctrlKey: true }))).toBe(false);
  });

  it("opens from anywhere when closed and focuses the search when open", () => {
    expect(settingsKeyAction(key(",", { ctrlKey: true }), false)).toBe("open");
    expect(settingsKeyAction(key(",", { ctrlKey: true }), true)).toBe("focus-search");
  });

  it("takes Ctrl+F only while Settings is open", () => {
    expect(isSettingsFindKey(key("f", { ctrlKey: true }))).toBe(true);
    expect(isSettingsFindKey(key("F", { ctrlKey: true }))).toBe(true);
    expect(isSettingsFindKey(key("f", { ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(settingsKeyAction(key("f", { ctrlKey: true }), true)).toBe("focus-search");
    expect(settingsKeyAction(key("f", { ctrlKey: true }), false)).toBeNull();
    expect(settingsKeyAction(key("k", { ctrlKey: true }), true)).toBeNull();
  });
});

describe("Esc", () => {
  const base = { overlayOpen: false, query: "", narrow: false, pageShown: false };

  it("leaves it to a dialog or menu open on top", () => {
    expect(escapeAction({ ...base, overlayOpen: true, query: "x" })).toBe("ignore");
  });
  it("clears the search before anything else", () => {
    expect(escapeAction({ ...base, query: "tray", narrow: true, pageShown: true })).toBe("clear-search");
  });
  it("goes back from a page in one column", () => {
    expect(escapeAction({ ...base, narrow: true, pageShown: true })).toBe("back");
  });
  it("closes from the list in one column and always in two", () => {
    expect(escapeAction({ ...base, narrow: true, pageShown: false })).toBe("close");
    expect(escapeAction({ ...base, narrow: false, pageShown: true })).toBe("close");
    expect(escapeAction(base)).toBe("close");
  });
});

describe("the window's state", () => {
  it("remembers the last section for the session", () => {
    rememberSection("computer");
    closeSettings();
    openSettings();
    expect(settingsOpen()).toBe(true);
    expect(settingsSection()).toBe("computer");
    openSettings("account");
    expect(settingsSection()).toBe("account");
    closeSettings();
    expect(settingsOpen()).toBe(false);
    expect(settingsSection()).toBe("account");
  });
});

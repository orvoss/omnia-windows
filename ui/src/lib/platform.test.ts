import { describe, expect, it } from "vitest";
import {
  badgeSettingDetail,
  badgeSettingLabel,
  closeToTrayDetail,
  closeToTrayLabel,
  formatShortcut,
  isMac,
  isWindows,
  notificationSoundLabel,
  startAtLoginDetail,
  startAtLoginLabel,
  staysInTraySummary,
  systemLanguageLabel,
  systemThemeLabel,
} from "./platform";

const WIN_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const MAC_UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15";
const LINUX_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15";

describe("platform helpers", () => {
  it("detects Windows, macOS, and Linux from userAgent", () => {
    expect(isWindows(WIN_UA)).toBe(true);
    expect(isMac(WIN_UA)).toBe(false);
    expect(isWindows(MAC_UA)).toBe(false);
    expect(isMac(MAC_UA)).toBe(true);
    expect(isWindows(LINUX_UA)).toBe(false);
    expect(isMac(LINUX_UA)).toBe(false);
  });

  it("formats keyboard shortcuts for macOS", () => {
    expect(formatShortcut("Ctrl+K", true)).toBe("⌘K");
    expect(formatShortcut("Ctrl+Shift+F", true)).toBe("⇧⌘F");
    expect(formatShortcut("Ctrl+,", true)).toBe("⌘,");
    expect(formatShortcut("Ctrl+Shift+A", false)).toBe("Ctrl+Shift+A");
  });

  it("orders macOS modifiers as Apple does: ⌃⌥⇧⌘", () => {
    expect(formatShortcut("Ctrl+Alt+Shift+K", true)).toBe("⌥⇧⌘K");
    expect(formatShortcut("Shift+Ctrl+K", true)).toBe("⇧⌘K");
    expect(formatShortcut("Alt+Ctrl+K", true)).toBe("⌥⌘K");
    expect(formatShortcut("Shift+Alt+K", true)).toBe("⌥⇧K");
    expect(formatShortcut("MacCtrl+Ctrl+F", true)).toBe("⌃⌘F");
    expect(formatShortcut("Ctrl+Shift+MacCtrl+Alt+Q", true)).toBe("⌃⌥⇧⌘Q");
    expect(formatShortcut("Alt+Up", true)).toBe("⌥↑");
    expect(formatShortcut("Ctrl++", true)).toBe("⌘+");
    expect(formatShortcut("Ctrl+-", true)).toBe("⌘-");
    expect(formatShortcut("K", true)).toBe("K");
    expect(formatShortcut("Ctrl+Alt+Shift+K", false)).toBe("Ctrl+Alt+Shift+K");
  });

  it("picks OS-appropriate settings labels", () => {
    expect(systemThemeLabel(WIN_UA)).toBe("Like Windows");
    expect(systemThemeLabel(MAC_UA)).toBe("Like macOS");
    expect(systemThemeLabel(LINUX_UA)).toBe("Like the Computer");

    expect(systemLanguageLabel(MAC_UA)).toBe("macOS's language");
    expect(startAtLoginLabel(MAC_UA)).toBe("Start omnia when You Log In");
    expect(badgeSettingLabel(MAC_UA)).toBe("Show Unread Count on the Dock");
    expect(badgeSettingDetail(MAC_UA)).toBe("A badge on omnia's Dock icon.");
  });

  it("says menu bar on macOS and tray elsewhere", () => {
    expect(startAtLoginDetail(true, MAC_UA)).toBe("It starts in the menu bar, so notifications come from the start.");
    expect(startAtLoginDetail(true, WIN_UA)).toBe("It starts in the tray, so notifications come from the start.");
    expect(startAtLoginDetail(false, MAC_UA)).toBe("Only installed builds can.");
    expect(closeToTrayLabel(MAC_UA)).toBe("Keep Running in the Menu Bar when the Window Is Closed");
    expect(closeToTrayLabel(LINUX_UA)).toBe("Keep Running in the Tray when the Window Is Closed");
    expect(closeToTrayDetail(true, MAC_UA)).toBe("Quit from the menu bar icon's menu.");
    expect(closeToTrayDetail(false, MAC_UA)).toBe("There's no menu bar icon here, so closing minimises the window.");
    expect(closeToTrayDetail(true, WIN_UA)).toBe("Quit from the tray icon's menu.");
    expect(closeToTrayDetail(false, LINUX_UA)).toBe("There's no tray icon here, so closing minimises the window.");
    expect(staysInTraySummary(MAC_UA)).toBe("stays in the menu bar");
    expect(staysInTraySummary(WIN_UA)).toBe("stays in the tray");
  });

  it("names notification sounds as the computer does", () => {
    expect(notificationSoundLabel("im", MAC_UA)).toBe("Chime");
    expect(notificationSoundLabel("mail", MAC_UA)).toBe("Bell");
    expect(notificationSoundLabel("reminder", MAC_UA)).toBe("Ping");
    expect(notificationSoundLabel("sms", MAC_UA)).toBe("Pop");
    expect(notificationSoundLabel("default", MAC_UA)).toBe("Default");
    expect(notificationSoundLabel("none", MAC_UA)).toBe("No sound");
    expect(notificationSoundLabel("im", WIN_UA)).toBe("Instant message");
    expect(notificationSoundLabel("sms", LINUX_UA)).toBe("Text message");
  });
});

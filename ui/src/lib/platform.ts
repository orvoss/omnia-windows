// Platform detection and OS-appropriate UI wording (Windows, macOS, Linux).

import type { Sound } from "./core";

function defaultUserAgent(): string {
  return typeof navigator !== "undefined" ? navigator.userAgent : "";
}

export function isWindows(ua = defaultUserAgent()): boolean {
  return /Windows/i.test(ua);
}

export function isMac(ua = defaultUserAgent()): boolean {
  return /Mac OS X|Macintosh/i.test(ua) && !/iPhone|iPad|iPod/i.test(ua);
}

// Apple's canonical modifier order: Control, Option, Shift, Command.
const MAC_MODIFIERS: [RegExp, string, number][] = [
  [/^MacCtrl$/i, "⌃", 0],
  [/^Alt$|^Option$/i, "⌥", 1],
  [/^Shift$/i, "⇧", 2],
  [/^Ctrl$|^Cmd$|^Meta$/i, "⌘", 3],
];
const MAC_KEYS: Record<string, string> = { Up: "↑", Down: "↓", Left: "←", Right: "→", Enter: "↩", Backspace: "⌫", Delete: "⌦", Tab: "⇥", Esc: "⎋" };

/**
 * Formats a desktop shortcut written with `Ctrl+` (and optional `Shift+`/`Alt+`) using macOS symbols on macOS, where
 * `Ctrl` is Command and the modifiers follow Apple's order ⌃⌥⇧⌘ (`Ctrl+Shift+F` is ⇧⌘F). `MacCtrl+` is the real
 * Control key there.
 */
export function formatShortcut(shortcut: string, mac = isMac()): string {
  if (!mac) return shortcut;
  const mods: { symbol: string; order: number }[] = [];
  let rest = shortcut;
  for (;;) {
    const plus = rest.indexOf("+");
    // A trailing "+" (or "++") is the key itself.
    if (plus <= 0 || plus === rest.length - 1) break;
    const word = rest.slice(0, plus);
    const mod = MAC_MODIFIERS.find(([re]) => re.test(word));
    if (!mod) break;
    if (!mods.some((m) => m.symbol === mod[1])) mods.push({ symbol: mod[1], order: mod[2] });
    rest = rest.slice(plus + 1);
  }
  mods.sort((a, b) => a.order - b.order);
  return mods.map((m) => m.symbol).join("") + (MAC_KEYS[rest] ?? rest);
}

export function systemThemeLabel(ua = defaultUserAgent()): string {
  if (isWindows(ua)) return "Like Windows";
  if (isMac(ua)) return "Like macOS";
  return "Like the Computer";
}

export function systemLanguageLabel(ua = defaultUserAgent()): string {
  if (isWindows(ua)) return "Windows' language";
  if (isMac(ua)) return "macOS's language";
  return "The computer's language";
}

export function startAtLoginLabel(ua = defaultUserAgent()): string {
  if (isWindows(ua)) return "Start omnia with Windows";
  if (isMac(ua)) return "Start omnia when You Log In";
  return "Start omnia when You Sign In";
}

export function badgeSettingLabel(ua = defaultUserAgent()): string {
  return isMac(ua) ? "Show Unread Count on the Dock" : "Show the Unread Count on the Taskbar";
}

export function badgeSettingDetail(ua = defaultUserAgent()): string {
  if (isWindows(ua)) return "A number on omnia's taskbar button.";
  if (isMac(ua)) return "A badge on omnia's Dock icon.";
  return "The count on omnia's launcher icon, where the desktop shows one.";
}

/** The Start at login row's detail: where omnia waits once it has started. */
export function startAtLoginDetail(canStart: boolean, ua = defaultUserAgent()): string {
  if (!canStart) return "Only installed builds can.";
  return isMac(ua)
    ? "It starts in the menu bar, so notifications come from the start."
    : "It starts in the tray, so notifications come from the start.";
}

/** The Close to tray row's label (the menu bar on macOS). */
export function closeToTrayLabel(ua = defaultUserAgent()): string {
  return isMac(ua) ? "Keep Running in the Menu Bar when the Window Is Closed" : "Keep Running in the Tray when the Window Is Closed";
}

/** The Close to tray row's detail: how to quit, or why closing only minimises. */
export function closeToTrayDetail(hasTray: boolean, ua = defaultUserAgent()): string {
  if (isMac(ua)) {
    return hasTray ? "Quit from the menu bar icon's menu." : "There's no menu bar icon here, so closing minimises the window.";
  }
  return hasTray ? "Quit from the tray icon's menu." : "There's no tray icon here, so closing minimises the window.";
}

/** This Computer's summary part for Close to tray. */
export function staysInTraySummary(ua = defaultUserAgent()): string {
  return isMac(ua) ? "stays in the menu bar" : "stays in the tray";
}

const SOUND_LABELS: Record<Sound, string> = {
  default: "Default",
  im: "Instant message",
  mail: "Mail",
  reminder: "Reminder",
  sms: "Text message",
  none: "No sound",
};
/** macOS has no Windows notification sounds: the core plays its own system sounds for these. */
const MAC_SOUND_LABELS: Record<Sound, string> = {
  default: "Default",
  im: "Chime",
  mail: "Bell",
  reminder: "Ping",
  sms: "Pop",
  none: "No sound",
};

/** What a notification sound is called on this computer. */
export function notificationSoundLabel(sound: Sound, ua = defaultUserAgent()): string {
  return (isMac(ua) ? MAC_SOUND_LABELS : SOUND_LABELS)[sound] ?? sound;
}

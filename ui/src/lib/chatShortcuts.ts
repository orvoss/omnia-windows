// Keyboard shortcuts for the open chat (or the focused row of the chat list): archive, read/unread, pin, mute and
// snooze. Chosen to stay clear of the other shortcuts (Ctrl+K, Ctrl+F, Ctrl+Shift+F, Ctrl+B/I/E and Ctrl+Shift+X/K in
// the composer, Alt+Up/Down) and of what a browser engine keeps for itself (Ctrl+Shift+I devtools, Ctrl+Shift+N,
// Ctrl+Shift+T, Ctrl+Shift+Delete). None of these is one: the page gets the key first and stops it.

import { formatShortcut, isMac } from "./platform";

export type ChatShortcut = "archive" | "toggleRead" | "pin" | "mute" | "snooze";

/** How each shows as a hint in the menus and in tooltips. */
export const SHORTCUT_HINTS: Record<ChatShortcut, string> = {
  archive: formatShortcut("Ctrl+Shift+A"),
  toggleRead: formatShortcut("Ctrl+U"),
  pin: formatShortcut("Ctrl+Shift+P"),
  mute: formatShortcut("Ctrl+Shift+M"),
  snooze: formatShortcut("Ctrl+Shift+S"),
};

type Keys = { key: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey?: boolean };

/** The shortcut a key press is, if any. By `key`, not `code`, so other layouts work; Cmd counts as Ctrl. */
export function chatShortcut(e: Keys): ChatShortcut | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  const key = e.key.toLowerCase();
  if (e.shiftKey) {
    if (key === "a") return "archive";
    if (key === "p") return "pin";
    if (key === "m") return "mute";
    if (key === "s") return "snooze";
    return null;
  }
  return key === "u" ? "toggleRead" : null;
}

/** The chat shortcut a macOS Go-menu action stands for (`desktop.rs`'s `archive`, `mute` and `mark-unread`). */
export function menuChatShortcut(action: string): ChatShortcut | null {
  if (action === "archive") return "archive";
  if (action === "mute") return "mute";
  if (action === "mark-unread") return "toggleRead";
  return null;
}

/** Which way a Go-menu action steps through the chats: -1 for the previous, 1 for the next. */
export function menuChatStep(action: string): -1 | 1 | null {
  if (action === "prev-chat") return -1;
  if (action === "next-chat") return 1;
  return null;
}

/** The rail view (as an index from 0) a Go-menu action opens: `go-view-3` is the third. */
export function menuViewIndex(action: string): number | null {
  const match = /^go-view-([1-9])$/.exec(action);
  return match ? Number(match[1]) - 1 : null;
}

/** Ctrl/Cmd+[ and Ctrl/Cmd+]: the previous and next chat, as the Go menu has them. */
export function chatBracketKey(e: Keys & { code?: string }): -1 | 1 | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return null;
  if (e.key === "[" || e.code === "BracketLeft") return -1;
  if (e.key === "]" || e.code === "BracketRight") return 1;
  return null;
}

/** Ctrl/Cmd+1 to 9: the rail's first to ninth view, as an index from 0. */
export function railViewKey(e: Keys): number | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return null;
  return /^[1-9]$/.test(e.key) ? Number(e.key) - 1 : null;
}

/** The item at `index` of `items`, or null past the end (a rail with fewer than nine views). */
export function itemAt<T>(items: readonly T[], index: number): T | null {
  return index >= 0 && index < items.length ? items[index] : null;
}

/** Whether keys are going into a text field: shortcuts leave those alone. */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as { tagName?: string; isContentEditable?: boolean } | null;
  if (!el?.tagName) return false;
  return el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable === true;
}

/**
 * Whether a key press is Alt+Up/Down, which opens the chat above or below. On macOS ⌥↑/⌥↓ move to the start or end of
 * a paragraph in a text field, so there they're left to the field while typing.
 */
export function isChatStepKey(
  e: Keys & { target: EventTarget | null },
  mac = isMac(),
): boolean {
  if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return false;
  if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return false;
  return !(mac && isTyping(e.target));
}

/**
 * The row the arrow keys land on when the list has focus: the one `step` (-1 up, 1 down) from `current` in `ids`,
 * stopping at the ends. With nothing focused yet, down is the first and up the last.
 */
export function moveFocus(ids: readonly string[], current: string | null, step: -1 | 1): string | null {
  if (ids.length === 0) return null;
  const at = current === null ? -1 : ids.indexOf(current);
  if (at < 0) return step === 1 ? ids[0] : ids[ids.length - 1];
  return ids[Math.min(ids.length - 1, Math.max(0, at + step))];
}

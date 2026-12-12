// Settings' window state and keys: whether it's open, the section last shown (kept for the session), and what Esc,
// Ctrl+, and Ctrl+F do. The key logic is pure so it can be tested.

import { createSignal } from "solid-js";
import type { RowKind } from "./settingsRows";

/** The sections, each with a page. */
export type SectionId = RowKind;

const [open, setOpen] = createSignal(false);
const [lastSection, setLastSection] = createSignal<SectionId>("notifications");
const [searchFocus, setSearchFocus] = createSignal(0);

export const settingsOpen = open;
/** The section last shown; Settings opens on it again until the app restarts. */
export const settingsSection = lastSection;
export const rememberSection = setLastSection;
/** Counts up each time the search box should take focus (Ctrl+, or Ctrl+F while Settings is open). */
export const searchFocusRequest = searchFocus;

export function openSettings(section?: SectionId) {
  if (section) setLastSection(section);
  setOpen(true);
}
export function closeSettings() {
  setOpen(false);
}
export function focusSettingsSearch() {
  setSearchFocus(searchFocus() + 1);
}

type KeyLike = { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean };

const withCtrl = (e: KeyLike) => (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey;

/** Ctrl+, : opens Settings from anywhere, the composer too (and focuses the search when it's open). */
export const isOpenSettingsKey = (e: KeyLike) => withCtrl(e) && e.key === ",";

/** Ctrl+F while Settings is open: the search box, not chat search. */
export const isSettingsFindKey = (e: KeyLike) => withCtrl(e) && e.key.toLowerCase() === "f";

export type EscapeContext = {
  /** A dialog, menu or picker is open on top (it takes Esc first). */
  overlayOpen: boolean;
  /** What's typed in the search box. */
  query: string;
  /** One column: the section list, then a page. */
  narrow: boolean;
  /** In one column, the page (not the list) is showing. */
  pageShown: boolean;
};

export type EscapeAction = "ignore" | "clear-search" | "back" | "close";

/** What Esc does: leave it to what's open inside, else clear the search, else go back from a page (one column), else close. */
export function escapeAction(c: EscapeContext): EscapeAction {
  if (c.overlayOpen) return "ignore";
  if (c.query !== "") return "clear-search";
  if (c.narrow && c.pageShown) return "back";
  return "close";
}

/** What the global key handler does with a keydown: open Settings, focus its search, or nothing. */
export function settingsKeyAction(e: KeyLike, isOpen: boolean): "open" | "focus-search" | null {
  if (isOpenSettingsKey(e)) return isOpen ? "focus-search" : "open";
  if (isOpen && isSettingsFindKey(e)) return "focus-search";
  return null;
}

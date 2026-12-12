// The layout style (omnia-android's `OmniaLayoutStyle`): Beeper's look (off), or the "clean layout" (on): no bubble over
// pinned chats, no lines between chats, regular-weight names for read chats, and a reply's quote inside its bubble.
// This computer's own, not synced (the phone's isn't either), kept in localStorage; `clean-layout` on the page's root
// element switches the style sheets.

import { createSignal } from "solid-js";

const KEY = "omnia.cleanLayout";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

const [cleanLayout, setCleanSignal] = createSignal(read());
export { cleanLayout };

/** Puts the layout style on the page. */
export function applyLayoutStyle() {
  document.documentElement.classList.toggle("clean-layout", cleanLayout());
}

export function setCleanLayout(on: boolean) {
  setCleanSignal(on);
  applyLayoutStyle();
  try {
    localStorage.setItem(KEY, on ? "1" : "0");
  } catch {
    // Not kept past this run; it still applies now.
  }
}

// How tall the chat list's rows are: comfortable (the phone's), or compact, which fits about a quarter more chats. This
// computer's own (localStorage); `compact-list` on the page's root switches the style sheets.

import { createSignal } from "solid-js";

const KEY = "omnia.compactList";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

const [compact, setCompact] = createSignal(read());
const apply = (on: boolean) => document.documentElement.classList.toggle("compact-list", on);
apply(compact());

export const compactList = compact;
/** A row's height and its picture's size (px). */
export const rowHeight = () => (compact() ? 56 : 72);
export const rowAvatar = () => (compact() ? 38 : 46);

export function setCompactList(on: boolean) {
  apply(on);
  setCompact(on);
  try {
    localStorage.setItem(KEY, on ? "1" : "0");
  } catch {
    // Not kept past this run; it still applies now.
  }
}

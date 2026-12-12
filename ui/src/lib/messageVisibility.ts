// "Show deleted and hidden messages" (omnia-android's OmniaMessageVisibility): one choice for every chat, kept on this
// computer only (localStorage), off by default. The core arranges the timeline, so it's told the choice at start-up
// and whenever it changes.

import { createSignal } from "solid-js";
import { core } from "./core";

const KEY = "omnia.showDeletedAndHidden";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

const [show, setShow] = createSignal(read());

/** Whether chats show deleted messages and the ones omnia hides (bridge notices, ads). */
export const showDeletedAndHidden = show;

/** Tells the core the saved choice; called when a session starts. */
export function syncMessageVisibility() {
  core.setShowHiddenMessages(show()).catch(() => {});
}

export function toggleShowDeletedAndHidden() {
  const next = !show();
  setShow(next);
  try {
    localStorage.setItem(KEY, next ? "1" : "0");
  } catch {
    // Not kept past this run; it still applies now.
  }
  syncMessageVisibility();
}

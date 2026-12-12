// NSFW mode: Element's "show media in timeline" set to off, shared with the account's other devices (the core keeps it
// in `m.media_preview_config`). While on, photos, videos and stickers show blurred until the user taps them.

import { createSignal } from "solid-js";
import { core } from "./core";
import { showError } from "./overlays";

const [nsfw, setNsfw] = createSignal(false);

/** Whether NSFW mode is on (also usable by the chat list's top bar). */
export const nsfwMode = nsfw;

/** The core says the setting changed (here or on another device). */
export function setNsfwFromCore(on: boolean) {
  setNsfw(on);
}

/** Asks the core for the setting (after sign-in, when the first event may have been missed). */
export function refreshNsfw() {
  core.nsfwMode().then(setNsfw, () => {});
}

export function toggleNsfw() {
  const next = !nsfw();
  setNsfw(next);
  core.setNsfwMode(next).catch((e) => {
    setNsfw(!next);
    showError(e);
  });
}

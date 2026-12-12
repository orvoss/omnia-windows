// How loud videos and audio play: the synced `playback` account data (core/src/omnia/playback.rs), so the level picked
// here is the one every omnia client starts at. While the slider moves only the page changes; the account data is
// written once it settles.

import { createSignal } from "solid-js";
import { core } from "./core";
import { session } from "./session";

export type Playback = { volume: number; muted: boolean };

/** How long the level has to stay put before it's saved. */
const SAVE_AFTER_MS = 600;

/** A change made here that isn't saved yet; it wins over the synced value until it is. */
const [pending, setPending] = createSignal<Playback | null>(null);
let saveTimer: number | undefined;

const clamp = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 1);

/** The current level and mute: a change being made here, else the synced one, else full and unmuted. */
export function playback(): Playback {
  const local = pending();
  if (local) return local;
  const synced = session.settings.playback as Partial<Playback> | undefined;
  return { volume: clamp(synced?.volume ?? 1), muted: synced?.muted === true };
}

/** Changes the level (0 to 1) and/or mute: at once on the page, and in the account data once it settles. */
export function setPlayback(change: Partial<Playback>) {
  const next = { ...playback(), ...change };
  next.volume = clamp(next.volume);
  setPending(next);
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    core
      .changeSettings({ type: "setPlayback", volume: next.volume, muted: next.muted })
      .then(() => {
        if (pending() === next) setPending(null);
      })
      .catch(() => {
        // Not saved (offline, say): let go of the local value, or it would block the synced one for good. The level
        // goes back to the synced one, unless it was changed again meanwhile (that change has its own save).
        if (pending() === next) setPending(null);
      });
  }, SAVE_AFTER_MS);
}

/** Puts the level and mute on a media element. */
export function applyPlayback(media: HTMLMediaElement, p: Playback = playback()) {
  if (Math.abs(media.volume - p.volume) > 0.001) media.volume = p.volume;
  if (media.muted !== p.muted) media.muted = p.muted;
}

// Reels in the chat (core/src/omnia/reels.rs): the Instagram and Messenger bridges send a reel they didn't fetch as
// its preview image. Shown, it's asked for once (the bridge fetches it and edits the message into the video); tapped,
// it opens in the media viewer as soon as the video comes, else offers to try again or open it in the browser. Port of
// omnia-android's OmniaReelResolving.

import { createEffect, createRoot, createSignal } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, type EventEntry } from "./core";
import { askToConfirm, attempt } from "./overlays";
import { session, setViewing } from "./session";

/** How long a fetched reel's spinner waits for the bridge's edit to come down sync. */
const EDIT_WAIT_MS = 30_000;

const [resolving, setResolving] = createSignal<ReadonlySet<string>>(new Set());
/** Reels asked for this run of the app, so each is asked once without a tap. */
const asked = new Set<string>();
/** The reel tapped while it was being fetched: the viewer opens it when it becomes a video. */
const [waiting, setWaiting] = createSignal<string | null>(null);

export const isResolving = (entry: EventEntry) => !!entry.eventId && resolving().has(entry.eventId);

function update(eventId: string, on: boolean) {
  const next = new Set(resolving());
  if (on) next.add(eventId);
  else next.delete(eventId);
  setResolving(next);
}

/** Asks the bridge for the reel's video; resolves to whether the bridge said it fetched it. */
function ask(entry: EventEntry): Promise<boolean> {
  const gen = session.generation();
  const eventId = entry.eventId;
  if (gen === null || !eventId || !entry.reel?.unresolved) return Promise.resolve(false);
  asked.add(eventId);
  update(eventId, true);
  return core
    .resolveReel(gen, entry.id)
    .then(
      () => new Promise<boolean>((done) => setTimeout(() => done(true), EDIT_WAIT_MS)),
      () => false,
    )
    .finally(() => update(eventId, false));
}

/** A reel came on screen: asked for once per run. */
export function reelShown(entry: EventEntry) {
  if (entry.reel?.unresolved && entry.eventId && !asked.has(entry.eventId) && !resolving().has(entry.eventId)) ask(entry);
}

/** A reel was clicked. */
export function openReel(entry: EventEntry) {
  if (entry.content.type === "video") return setViewing(entry.id);
  if (!entry.reel) return;
  if (!entry.reel.unresolved) return attempt(openUrl(entry.reel.url));
  setWaiting(entry.id);
  if (isResolving(entry)) return;
  ask(entry).then(() => {
    // Still a picture once the wait is over: the bridge couldn't get it.
    const now = session.timeline.find((e) => e.kind === "event" && e.id === entry.id) as EventEntry | undefined;
    if (waiting() !== entry.id || now?.content.type === "video") return;
    setWaiting(null);
    askToConfirm({
      title: "The reel didn't come",
      text: "The bridge couldn't fetch this reel. Try again, or watch it in the browser.",
      confirm: "Try again",
      onConfirm: () => openReel(now ?? entry),
      other: { label: "Open in browser", onSelect: () => attempt(openUrl(entry.reel!.url)) },
    });
  });
}

// The tapped reel opens in the viewer when the bridge's edit makes it a video.
createRoot(() =>
  createEffect(() => {
    const id = waiting();
    if (!id) return;
    const entry = session.timeline.find((e) => e.kind === "event" && e.id === id) as EventEntry | undefined;
    if (!entry) return setWaiting(null);
    if (entry.content.type === "video") {
      setWaiting(null);
      setViewing(id);
    }
  }),
);

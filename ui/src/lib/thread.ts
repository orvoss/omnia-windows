// The open thread: its messages, as the core's `thread` events patch them. Like the chat's timeline, each opening has a
// generation; commands on the thread's messages (react, remove, ...) take it just as the chat's do.

import { batch, createSignal } from "solid-js";
import { createStore, produce, reconcile } from "solid-js/store";
import { applyDiff } from "./diff";
import { core, type CoreEvent, type TimelineEntry } from "./core";

const [generation, setGeneration] = createSignal<number | null>(null);
const [entries, setEntries] = createStore<TimelineEntry[]>([]);
const [root, setRoot] = createSignal<string | null>(null);
const [atStart, setAtStart] = createSignal(false);
let newest = 0;

export const thread = { generation, entries, root, atStart };

export function handleThreadEvent(event: Extract<CoreEvent, { type: "thread" }>) {
  // The first page arrives before `openThread` returns its generation: adopt it for the thread being opened.
  if (generation() === null && event.rootEventId === root() && event.generation > newest) {
    newest = event.generation;
    setGeneration(event.generation);
  }
  if (event.generation !== generation()) return;
  setEntries(produce((list) => event.diffs.forEach((d) => applyDiff(list, d))));
}

/** Opens a thread of a chat in the thread pane. Throws the core's error sentence. */
export async function openThread(roomId: string, rootEventId: string): Promise<void> {
  const previous = generation();
  batch(() => {
    setGeneration(null);
    setEntries(reconcile([]));
    setAtStart(false);
    setRoot(rootEventId);
  });
  if (previous !== null) core.closeThread(previous).catch(() => {});
  const next = await core.openThread(roomId, rootEventId);
  if (root() !== rootEventId) {
    newest = Math.max(newest, next);
    core.closeThread(next).catch(() => {});
  } else if (generation() !== next) {
    newest = Math.max(newest, next);
    setGeneration(next);
  }
}

export function closeThread() {
  const previous = generation();
  batch(() => {
    setGeneration(null);
    setEntries(reconcile([]));
    setRoot(null);
  });
  if (previous !== null) core.closeThread(previous).catch(() => {});
}

/** Loads older messages of the thread (until the start is reached). */
export async function loadMore(): Promise<void> {
  const gen = generation();
  if (gen === null || atStart()) return;
  const reached = await core.paginateThread(gen);
  if (generation() === gen) setAtStart(reached);
}

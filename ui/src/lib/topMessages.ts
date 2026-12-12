// Top messages: the open chat's messages with the most reactions in a period, like Telegram's popular posts. The live
// timeline is paginated back to the period's start (bounded, and the user can stop it); Telegram chats use Telegram's
// own counts from omnia's server, as the bridge drops a channel's reactions, and need no history when every room of
// the chat is a Telegram chat. Port of omnia-android's `presentOmniaTopMessages`.

import { createSignal } from "solid-js";
import { core, errorText, type EventEntry } from "./core";
import { session } from "./session";
import { isTelegramChat, periodStart, type TgTop, type TopPeriod } from "./telegram";
import { chatRowOf } from "./telegramActions";

/** `paginate_until` loads a few pages per call: this many calls at most (the chat's whole history, near enough). */
const MAX_CALLS = 60;

const [shown, setShown] = createSignal(false);
const [period, setPeriodSignal] = createSignal<TopPeriod>("week");
const [loading, setLoading] = createSignal(false);
const [telegramLoading, setTelegramLoading] = createSignal(false);
const [reachedStart, setReachedStart] = createSignal(false);
const [telegramTop, setTelegramTop] = createSignal<TgTop | null>(null);
const [telegramCoversAll, setTelegramCoversAll] = createSignal(false);
const [since, setSince] = createSignal<number | null>(null);
const [problem, setProblem] = createSignal<string | null>(null);

export const topMessages = { shown, period, loading, telegramLoading, reachedStart, telegramTop, telegramCoversAll, since, problem };

let run = 0;
let stopped = false;

/** The rooms the open chat is made of (a merged chat has several). */
function roomsOfOpenChat(): string[] {
  const id = session.openRoomId();
  const row = chatRowOf(id);
  return row ? [row.roomId, ...row.mergedRoomIds] : id ? [id] : [];
}

export function openTopMessages() {
  setShown(true);
  void refresh();
}

export function closeTopMessages() {
  run++;
  setShown(false);
}

export function setTopPeriod(next: TopPeriod) {
  setPeriodSignal(next);
  void refresh();
}

/** Stops loading older messages (what is loaded stays ranked). */
export function stopLoadingTop() {
  stopped = true;
  setLoading(false);
}

/** Starts again for the open chat and the chosen period. */
async function refresh() {
  const token = ++run;
  const gen = session.generation();
  const rooms = roomsOfOpenChat();
  const start = periodStart(period());
  stopped = false;
  batchReset(start);
  if (gen === null || rooms.length === 0) return;

  const telegramChat = isTelegramChat(chatRowOf(session.openRoomId()));
  let covered = false;
  if (telegramChat) {
    setTelegramLoading(true);
    core
      .topMessages(rooms, start)
      .then((top) => {
        if (token !== run) return;
        setTelegramTop(top);
        covered = rooms.every((r) => top.telegramRooms.includes(r));
        setTelegramCoversAll(covered);
      })
      // The server may not have the service set up: the chat's own reactions still rank.
      .catch(() => {})
      .finally(() => token === run && setTelegramLoading(false));
  }

  setLoading(true);
  try {
    for (let i = 0; i < MAX_CALLS; i++) {
      if (token !== run || stopped || covered) break;
      const progress = await core.paginateUntil(gen, start ?? 0);
      if (token !== run) return;
      if (progress.atStart) setReachedStart(true);
      if (progress.done) break;
    }
  } catch (e) {
    if (token === run) setProblem(errorText(e));
  } finally {
    if (token === run) setLoading(false);
  }
}

function batchReset(start: number | null) {
  setSince(start);
  setReachedStart(false);
  setTelegramTop(null);
  setTelegramCoversAll(false);
  setTelegramLoading(false);
  setProblem(null);
  setLoading(false);
}

/** The loaded messages of the open chat, oldest first (not albums: the reactions are the messages' own). */
export function loadedEvents(): EventEntry[] {
  return session.timeline.filter((e): e is EventEntry => e.kind === "event");
}

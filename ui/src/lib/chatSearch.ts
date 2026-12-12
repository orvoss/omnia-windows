// Search inside one chat (omnia-android's `OmniaChatSearch`): the side pane's search over the open chat (every room of a
// merged chat), on the SDK's index and omnia's server (the core's `search_messages` with the chat's rooms). Results
// are shown newest first, with the words highlighted, and more load as the list scrolls. Clicking one focuses the
// message in the chat. Kept apart from the global search (`search.ts`), which has its own overlay and results.

import { batch, createSignal } from "solid-js";
import { core, type ChatRow } from "./core";
import { showPane } from "./panes";
import type { MessageResult } from "./search";

const [query, setQueryValue] = createSignal("");
const [results, setResults] = createSignal<MessageResult[]>([]);
const [loading, setLoading] = createSignal(false);
const [end, setEnd] = createSignal(true);
const [error, setError] = createSignal<string | null>(null);

export const chatSearch = { query, results, loading, end, error };

/** The chat the results are for (a merged chat's rooms), so the pane starts fresh in another chat. */
let rooms: string[] = [];
/** The search whose results show (the core's id), and a count of query changes to drop answers to older ones. */
let current = 0;
let asked = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
/** Searches of the core are one at a time: a search made since (the global one) has made this one's id stale. */
const STALE = "That search is over";

/** The results newest first (the index and the server each page in their own order). */
export function newestFirst(list: readonly MessageResult[]): MessageResult[] {
  return [...list].sort((a, b) => b.timestamp - a.timestamp);
}

/** Opens the search pane for the chat `row`; what was searched there stays if it's the same chat. */
export function openChatSearchPane(row: Pick<ChatRow, "roomId" | "mergedRoomIds">): void {
  const next = [row.roomId, ...row.mergedRoomIds];
  if (next.join() !== rooms.join()) resetChatSearch();
  rooms = next;
  showPane({ kind: "search" });
}

export function setChatQuery(text: string): void {
  setQueryValue(text);
  run(200);
}

function run(delay: number): void {
  clearTimeout(timer);
  const id = ++asked;
  timer = setTimeout(() => void first(id), delay);
}

async function first(id: number): Promise<void> {
  const text = query().trim();
  batch(() => {
    setError(null);
    setResults([]);
    setEnd(!text);
    setLoading(!!text);
  });
  if (!text) return;
  try {
    const page = await core.searchMessages(text, rooms);
    if (id !== asked) return;
    current = page.search;
    batch(() => {
      setResults(newestFirst(page.results));
      setEnd(page.end);
      setLoading(false);
    });
    // A first page with nothing to show (all hidden, or only the server's left): look further.
    if (!page.end && page.results.length < 10) void loadMoreChat();
  } catch (e) {
    if (id !== asked) return;
    batch(() => {
      setLoading(false);
      setEnd(true);
      setError(typeof e === "string" ? e : "Search didn't work. Check your connection and try again.");
    });
  }
}

/** Loads the next page, if there is one and none is loading (the pane calls this as the list scrolls near its end). */
export async function loadMoreChat(): Promise<void> {
  if (loading() || end() || !query().trim()) return;
  const search = current;
  const id = asked;
  setLoading(true);
  try {
    const page = await core.searchMore(search);
    if (id !== asked || search !== current) return;
    batch(() => {
      setResults(newestFirst([...results(), ...page.results]));
      setEnd(page.end);
      setLoading(false);
    });
  } catch (e) {
    if (id !== asked) return;
    // The core keeps one search: if another (the global one) took its place, start this one again.
    if (typeof e === "string" && e.includes(STALE)) {
      setLoading(false);
      run(0);
      return;
    }
    batch(() => (setLoading(false), setEnd(true)));
  }
}

/** Forgets the search (another chat, signing out). */
export function resetChatSearch(): void {
  clearTimeout(timer);
  asked++;
  current = 0;
  rooms = [];
  batch(() => {
    setQueryValue("");
    setResults([]);
    setEnd(true);
    setLoading(false);
    setError(null);
  });
}

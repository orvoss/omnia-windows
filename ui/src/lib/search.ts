// Search (the phone's global search): chats by name (omnia's names too) and messages (the SDK's index, then the
// server's `/search`). Ctrl+K opens it on chats, Ctrl+Shift+F on messages in every
// chat (Ctrl+F searches the open chat in the side pane, `chatSearch.ts`). What was searched stays until the next
// search, so Ctrl+Shift+F after opening a result shows the results again.

import { batch, createSignal } from "solid-js";
import { core, type ChatRow, type Network } from "./core";

export type SearchTab = "chats" | "messages";
/** A message search's rooms: one chat's (a merged chat's every room), or every chat when null. */
export type SearchScope = { name: string; rooms: string[] } | null;

export type MessageResult = {
  chatRoomId: string;
  roomId: string;
  eventId: string;
  chatName: string;
  chatAvatar: string | null;
  network: Network | null;
  isDm: boolean;
  senderName: string;
  own: boolean;
  body: string;
  timestamp: number;
};
export type SearchPage = { search: number; results: MessageResult[]; end: boolean };

const [open, setOpen] = createSignal(false);
const [tab, setTab] = createSignal<SearchTab>("chats");
const [query, setQueryValue] = createSignal("");
const [scope, setScope] = createSignal<SearchScope>(null);
const [chats, setChats] = createSignal<ChatRow[]>([]);
const [messages, setMessages] = createSignal<MessageResult[]>([]);
/** Loading the first page or more. */
const [loading, setLoading] = createSignal(false);
const [end, setEnd] = createSignal(true);
const [error, setError] = createSignal<string | null>(null);

export const search = { open, tab, query, scope, chats, messages, loading, end, error };

/** The message search whose results show; answers for older ones are dropped. */
let current = 0;
/** Bumped by every query change, to drop answers to older queries. */
let asked = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

/** Whether the query asks for the hidden chats ("hid", "hidden", "hidden chats"): a "Hidden chats" entry is offered with the results. */
export function matchesHidden(query: string): boolean {
  const q = query.trim().toLowerCase().replace(/\s+/g, " ");
  return (q.length >= 3 && "hidden chats".startsWith(q)) || q.startsWith("hidden ");
}

/** Opens search on `tab`; messages in `inChat` if given, else everywhere. */
export function openSearch(next: SearchTab, inChat: SearchScope = null): void {
  batch(() => {
    const scopeChanged = next === "messages" && (inChat?.rooms.join() ?? "") !== (scope()?.rooms.join() ?? "");
    const tabChanged = next !== tab();
    setTab(next);
    if (next === "messages") setScope(inChat);
    setOpen(true);
    // Messages stay as they were for the same chat; chats are quick to find again (and may have changed).
    if (scopeChanged || tabChanged || next === "chats") run(0);
  });
}

export function closeSearch(): void {
  setOpen(false);
}

export function setQuery(text: string): void {
  setQueryValue(text);
  run(150);
}

export function switchTab(next: SearchTab): void {
  if (tab() === next) return;
  setTab(next);
  run(0);
}

/** Searches every chat instead of the one it was in. */
export function searchEverywhere(): void {
  setScope(null);
  run(0);
}

/** Runs the query on the current tab, after `delay` ms of no typing. */
function run(delay: number): void {
  clearTimeout(timer);
  const id = ++asked;
  timer = setTimeout(() => void (tab() === "chats" ? runChats(id) : runMessages(id)), delay);
}

async function runChats(id: number): Promise<void> {
  const text = query().trim();
  try {
    const found = text ? await core.searchChats(text) : (await core.everyChat()).slice(0, 8);
    if (id === asked) setChats(found);
  } catch {
    if (id === asked) setChats([]);
  }
}

async function runMessages(id: number): Promise<void> {
  const text = query().trim();
  batch(() => {
    setError(null);
    setMessages([]);
    setEnd(!text);
    setLoading(!!text);
  });
  try {
    const page = await core.searchMessages(text, scope()?.rooms ?? null);
    if (id !== asked) return;
    current = page.search;
    batch(() => {
      setMessages(page.results);
      setEnd(page.end);
      setLoading(false);
    });
    // A first page with nothing to show (all hidden, or only the server's left): look further.
    if (!page.end && page.results.length < 10) void loadMore();
  } catch (e) {
    if (id !== asked) return;
    batch(() => {
      setLoading(false);
      setEnd(true);
      setError(typeof e === "string" ? e : "Couldn't search messages.");
    });
  }
}

/** Loads the next page of messages, if there is one and none is loading. */
export async function loadMore(): Promise<void> {
  if (loading() || end() || !query().trim()) return;
  const search = current;
  setLoading(true);
  try {
    const page = await core.searchMore(search);
    if (search !== current) return;
    batch(() => {
      setMessages([...messages(), ...page.results]);
      setEnd(page.end);
      setLoading(false);
    });
  } catch {
    if (search === current) batch(() => (setLoading(false), setEnd(true)));
  }
}

/** Forgets everything (after signing out). */
export function resetSearch(): void {
  clearTimeout(timer);
  asked++;
  current = 0;
  batch(() => {
    setOpen(false);
    setQueryValue("");
    setScope(null);
    setChats([]);
    setMessages([]);
    setEnd(true);
    setLoading(false);
    setError(null);
  });
}

/** `text` cut into the parts that match `query` (any case) and the rest, for highlighting. */
export function highlight(text: string, query: string): { text: string; hit: boolean }[] {
  const words = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!words.length) return [{ text, hit: false }];
  const parts: { text: string; hit: boolean }[] = [];
  const re = new RegExp(words.join("|"), "gi");
  let last = 0;
  for (const m of text.matchAll(re)) {
    if (!m[0]) continue;
    if (m.index > last) parts.push({ text: text.slice(last, m.index), hit: false });
    parts.push({ text: m[0], hit: true });
    last = m.index + m[0].length;
  }
  if (last < text.length) parts.push({ text: text.slice(last), hit: false });
  return parts;
}

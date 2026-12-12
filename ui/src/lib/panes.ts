// The chat's third pane: which panel is open on the right of the chat (details, members, pinned messages, threads,
// polls, shared media, one thread). Panels opened from another one (a member from the list, a thread from the list)
// stack, so the pane's back arrow returns to the list.

import { createSignal } from "solid-js";
import type { MemberInfo } from "./core";

export type Pane =
  | { kind: "details" }
  /** The contact card of a person of the People view (lib/people.ts). */
  | { kind: "contact" }
  | { kind: "members" }
  | { kind: "profile"; member: MemberInfo }
  | { kind: "pinned" }
  | { kind: "threads" }
  | { kind: "polls" }
  | { kind: "media" }
  /** Search inside the open chat (lib/chatSearch.ts). */
  | { kind: "search" }
  /** `roomId`: the room the thread is in, when that isn't the open chat's main room (a merged chat). */
  | { kind: "thread"; rootEventId: string; roomId?: string | null }
  /** A Telegram channel post's comments; `roomId` is the post's room. */
  | { kind: "comments"; eventId: string; roomId: string };

const [stack, setStack] = createSignal<Pane[]>([]);

/** The panel showing, if any. */
export const pane = () => stack().at(-1) ?? null;
/** Whether a panel is open to go back from (the pane's back arrow). */
export const canGoBack = () => stack().length > 1;

/** Opens a panel in place of whatever is open (the chat menu's items, the header). */
export function showPane(next: Pane) {
  setStack([next]);
}

/** Opens a panel on top of the current one (a member from the member list). */
export function pushPane(next: Pane) {
  setStack([...stack(), next]);
}

export function goBack() {
  setStack(stack().slice(0, -1));
}

export function closePane() {
  setStack([]);
}

/** Opens the thread started by a message (its event id). */
export function openThreadPane(rootEventId: string, roomId: string | null = null) {
  const current = pane();
  // From the threads list the thread stacks, so back returns to the list; elsewhere it replaces the panel.
  if (current?.kind === "threads") pushPane({ kind: "thread", rootEventId, roomId });
  else showPane({ kind: "thread", rootEventId, roomId });
}

/** Under this width the pane covers the timeline instead of sitting beside it (also in Inbox.css). */
export const OVERLAY_BELOW = 1000;

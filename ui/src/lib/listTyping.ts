// "typing…" in the chat list (omnia-android's `OmniaChatListTyping`): a row's preview says who is typing in place of the
// message. The core watches the typing notices of the rooms the list says it shows; the server only passes typing on for
// rooms in the sync, and only from networks whose bridge passes it on.

import type { ChatRow } from "./core";

/** The core watches no more rooms than this (the phone's limit: the list is about 20 rows, more would be a bug). */
export const MAX_WATCHED = 60;

type Rooms = Pick<ChatRow, "roomId" | "mergedRoomIds">;

/** The rooms to watch for typing: the rows on screen (every room of a merged chat) and the pinned chats, each once. */
export function roomsToWatch(visible: readonly Rooms[], pinned: readonly Rooms[]): string[] {
  const rooms: string[] = [];
  for (const row of [...visible, ...pinned]) {
    for (const id of [row.roomId, ...row.mergedRoomIds]) if (!rooms.includes(id)) rooms.push(id);
  }
  return rooms.slice(0, MAX_WATCHED);
}

/** Who is typing in the chat (any room of a merged chat), or null when no one is. */
export function typingIn(chat: Rooms, typing: Readonly<Record<string, readonly string[]>>): string[] | null {
  const names = [chat.roomId, ...chat.mergedRoomIds].flatMap((id) => typing[id] ?? []);
  return names.length > 0 ? names : null;
}

/** "typing…" in a DM (or a chat named after the one typing), else "Ann is typing…" or "3 people are typing…". */
export function previewTypingText(names: readonly string[], chat: Pick<ChatRow, "isDm" | "name">): string {
  const named = names.filter((n) => n.trim() !== "");
  if (chat.isDm || named.length === 0 || (named.length === 1 && named[0] === chat.name)) return "typing…";
  if (named.length === 1) return `${named[0]} is typing…`;
  return names.length === 1 ? "1 person is typing…" : `${names.length} people are typing…`;
}

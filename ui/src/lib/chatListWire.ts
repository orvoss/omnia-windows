// The chat list's rows as the core sends them (core/src/matrix/chat_list_shown.rs): folder rows come without their
// chats, which arrive apart, by folder id, only when they change. These put them back, so the session's rows (and
// everything that reads them: flattenFolders, listedChats, the chat list) look as if they had come whole.

import type { ChatRow, WireChatRow } from "./core";
import type { ListDiff } from "./diff";

/** Each folder's chats, by folder id, as last sent. */
export type FolderChats = Record<string, ChatRow[]>;

/** The folders' chats known after an event: the event's (each folder whose chats changed, every folder's after the
 * core resends the list) over the ones already known. A folder that left the list is sent again when it comes back,
 * so an old entry is never used for it. */
export function nextFolderChats(known: FolderChats, sent: FolderChats | undefined): FolderChats {
  return sent ? { ...known, ...sent } : known;
}

/** `row` with its folder's chats: the ones it came with, else the known ones. A folder whose chats aren't known
 * (an event was missed) gets none, and its id is added to `missing`. */
export function withFolderChats(row: WireChatRow, known: FolderChats, missing?: string[]): ChatRow {
  const folder = row.folder;
  if (!folder || folder.chats) return row as ChatRow;
  const chats = known[folder.id];
  if (!chats) missing?.push(folder.id);
  // A copy: the store may patch the row's array in place, which must not change the known chats.
  return { ...row, folder: { ...folder, chats: chats ? [...chats] : [] } };
}

/** `diff` with its rows' folder chats put back. */
export function withFolderChatsIn(diff: ListDiff<WireChatRow>, known: FolderChats, missing?: string[]): ListDiff<ChatRow> {
  const fill = (row: WireChatRow) => withFolderChats(row, known, missing);
  switch (diff.op) {
    case "append":
    case "reset":
      return { ...diff, values: diff.values.map(fill) };
    case "pushFront":
    case "pushBack":
    case "insert":
    case "set":
      return { ...diff, value: fill(diff.value) };
    default:
      return diff;
  }
}

/** Gives the folder rows already in `list` the chats `changed` has for them (in place, as inside a store's `produce`). */
export function refillFolders(list: ChatRow[], changed: FolderChats): void {
  for (const row of list) {
    const chats = row.folder ? changed[row.folder.id] : undefined;
    if (row.folder && chats) row.folder.chats = [...chats];
  }
}

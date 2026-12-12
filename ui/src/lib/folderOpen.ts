// Folders open in place in the chat list: a folder row's chats show indented under it. Which folders are open is kept
// on this computer (localStorage), and several can be open at once.

import { createSignal } from "solid-js";
import type { ChatRow } from "./core";

const STORAGE_KEY = "omnia.openFolders";

/** A row of the list as drawn: a chat or folder row, and the folder it is shown under (null for a top-level row). */
export type ListRow = { row: ChatRow; parent: string | null };

/** The folder ids kept in the stored text; anything unreadable is "none open". */
export function parseOpenFolders(text: string | null): string[] {
  if (!text) return [];
  try {
    const value: unknown = JSON.parse(text);
    return Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : [];
  } catch {
    return [];
  }
}

/** The set of open folders after `id` is opened or closed. */
export function withFolderOpen(open: ReadonlySet<string>, id: string, isOpen: boolean): Set<string> {
  const next = new Set(open);
  if (isOpen) next.add(id);
  else next.delete(id);
  return next;
}

function load(): ReadonlySet<string> {
  try {
    return new Set(parseOpenFolders(localStorage.getItem(STORAGE_KEY)));
  } catch {
    return new Set();
  }
}

const [openIds, setOpenIds] = createSignal<ReadonlySet<string>>(load());

/** The ids of the folders that are open. */
export const openFolderIds = openIds;

export const isFolderOpen = (id: string): boolean => openIds().has(id);

export function setFolderOpen(id: string, open: boolean): void {
  const next = withFolderOpen(openIds(), id, open);
  setOpenIds(next);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify([...next]));
  } catch {
    // Not kept this time (private window, blocked storage): it still works until the window closes.
  }
}

export function toggleFolder(id: string): void {
  setFolderOpen(id, !isFolderOpen(id));
}

/**
 * The rows to draw: each folder row that is open is followed by its chats (as the core ordered them). A pinned folder
 * has no row in the list (it is a circle above it), so while it is open its row is put first, which is where clicking
 * the circle takes you.
 */
export function flattenFolders(rows: readonly ChatRow[], open: ReadonlySet<string>, pinned: readonly ChatRow[] = []): ListRow[] {
  const list: ListRow[] = [];
  const add = (row: ChatRow) => {
    list.push({ row, parent: null });
    if (row.folder && open.has(row.folder.id)) for (const chat of row.folder.chats) list.push({ row: chat, parent: row.folder.id });
  };
  pinned.filter((p) => p.folder && open.has(p.folder.id)).forEach(add);
  rows.forEach(add);
  return list;
}

/** Every chat the list can show, a folder's chats too, whether it is open or not: to find a chat by id or room. */
export function listedChats(pinned: readonly ChatRow[], rows: readonly ChatRow[]): ChatRow[] {
  return [...pinned, ...rows].flatMap((row) => [row, ...(row.folder?.chats ?? [])]);
}

/** What a key does on a row with the list's keyboard focus. */
export type TreeKey = "toggle" | "open" | "close" | "firstChild" | "parent";

/**
 * Enter on a folder opens or closes it. Right opens it, or goes to its first chat when it is open. Left closes an
 * open folder, or goes from a chat to its folder.
 */
export function treeKey(key: string, row: { isFolder: boolean; open: boolean; parent: string | null }): TreeKey | null {
  if (key === "Enter") return row.isFolder ? "toggle" : null;
  if (key === "ArrowRight") return row.isFolder ? (row.open ? "firstChild" : "open") : null;
  if (key === "ArrowLeft") {
    if (row.isFolder && row.open) return "close";
    return row.parent !== null ? "parent" : null;
  }
  return null;
}

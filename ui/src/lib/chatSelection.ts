// Multi-select on the chat list (omnia-android's `OmniaChatSelectionPresenter`): "Select" in a chat's menu, or
// Ctrl/Shift+click, starts selecting; rows then toggle, a bar replaces the list's top bar, and Esc ends it. Pin, read
// and low priority are the single-chat call made once per selected chat (they're Matrix's own per-room settings), but
// what is kept in account data (archive, hide, snooze, a timed mute) is written once for the whole selection.

import { createSignal } from "solid-js";
import type { ChatRow, SettingsChange } from "./core";

/** The selected chats' list ids (`ChatRow.id`), in the order they were picked. */
const [selectedIds, setSelectedIds] = createSignal<string[]>([]);

export const selection = selectedIds;

/** Whether chats are being selected (as soon as one is picked; deselecting the last one ends it). */
export const isSelecting = () => selectedIds().length > 0;

/** Chats only: not a folder or an invite. */
export function canSelect(row: Pick<ChatRow, "folder" | "invited">): boolean {
  return !row.folder && !row.invited;
}

/** Starts selecting with this chat picked. */
export function startSelecting(row: Pick<ChatRow, "id" | "folder" | "invited">): void {
  if (canSelect(row)) setSelectedIds([row.id]);
}

/** Picks or unpicks a chat; unpicking the last one ends the selection. */
export function toggleSelected(row: Pick<ChatRow, "id" | "folder" | "invited">): void {
  if (!canSelect(row)) return;
  setSelectedIds((ids) => (ids.includes(row.id) ? ids.filter((i) => i !== row.id) : [...ids, row.id]));
}

export function isSelected(id: string): boolean {
  return selectedIds().includes(id);
}

export function stopSelecting(): void {
  setSelectedIds([]);
}

/** Picks the chat's row, or the range from the last picked one to it (Shift), in the order of `visible`. */
export function extendSelection(visible: readonly Pick<ChatRow, "id" | "folder" | "invited">[], to: string): void {
  const last = selectedIds().at(-1);
  const from = last === undefined ? -1 : visible.findIndex((r) => r.id === last);
  const end = visible.findIndex((r) => r.id === to);
  if (from < 0 || end < 0) {
    const row = visible[end];
    if (row) toggleSelected(row);
    return;
  }
  const [a, b] = from < end ? [from, end] : [end, from];
  const range = visible.slice(a, b + 1).filter(canSelect).map((r) => r.id);
  setSelectedIds((ids) => [...ids, ...range.filter((id) => !ids.includes(id))]);
}

/** The ids of the chats in `visible` that can be selected, in order (a chat listed twice counts once). */
function selectableIds(visible: readonly Pick<ChatRow, "id" | "folder" | "invited">[]): string[] {
  return [...new Set(visible.filter(canSelect).map((r) => r.id))];
}

/** Whether every chat in `visible` that can be selected is picked in `current` (false when there's none to pick). */
export function allSelected(visible: readonly Pick<ChatRow, "id" | "folder" | "invited">[], current: readonly string[]): boolean {
  const all = selectableIds(visible);
  return all.length > 0 && all.every((id) => current.includes(id));
}

/**
 * What Select All gives: every selectable chat in `visible` when some aren't picked yet (what was picked stays first,
 * in the order it was picked), or nothing when all of them are (Deselect All, which ends the selection).
 */
export function selectAllOrNone(visible: readonly Pick<ChatRow, "id" | "folder" | "invited">[], current: readonly string[]): string[] {
  if (allSelected(visible, current)) return [];
  const all = selectableIds(visible);
  const kept = current.filter((id) => all.includes(id));
  return [...kept, ...all.filter((id) => !kept.includes(id))];
}

/** Select All / Deselect All for the chats in `visible`. */
export function toggleSelectAll(visible: readonly Pick<ChatRow, "id" | "folder" | "invited">[]): void {
  setSelectedIds((ids) => selectAllOrNone(visible, ids));
}

/** What the selection bar's buttons do, for the selected chats (the phone's `OmniaChatSelectionState`). */
export type SelectionFacts = {
  /** "Mark as read" when at least half have new content, else "Mark as unread". */
  markAsRead: boolean;
  allPinned: boolean;
  allMuted: boolean;
  allArchived: boolean;
  allLowPriority: boolean;
  allHidden: boolean;
};

const hasNewContent = (r: ChatRow) => r.unread > 0 || r.mentions > 0 || r.notifications > 0 || r.markedUnread;

export function selectionFacts(chats: readonly ChatRow[], hiddenRooms: ReadonlySet<string>): SelectionFacts {
  const every = (test: (r: ChatRow) => boolean) => chats.length > 0 && chats.every(test);
  return {
    markAsRead: chats.length > 0 && chats.filter(hasNewContent).length * 2 >= chats.length,
    allPinned: every((r) => r.pinned),
    allMuted: every((r) => r.muted),
    allArchived: every((r) => r.archived),
    allLowPriority: every((r) => r.lowPriority),
    allHidden: every((r) => [r.roomId, ...r.mergedRoomIds].some((id) => hiddenRooms.has(id))),
  };
}

/** Every room of a chat (a merged chat's too). */
const roomsOf = (chat: Pick<ChatRow, "roomId" | "mergedRoomIds">) => [chat.roomId, ...chat.mergedRoomIds];

/**
 * The rooms that are hidden, for `allHidden`: the hidden chats' and those in a hidden folder (a chat in a hidden folder
 * is hidden too: omnia-android's faef5af4f3), from the synced `hidden` and `folders`.
 */
export function hiddenRoomsOf(
  hidden: { rooms?: string[]; folders?: string[] } | undefined,
  folders: { id: string; rooms: string[] }[] | undefined,
): Set<string> {
  const rooms = new Set(hidden?.rooms ?? []);
  for (const folder of folders ?? []) if (hidden?.folders?.includes(folder.id)) folder.rooms.forEach((r) => rooms.add(r));
  return rooms;
}

/** Archives the selection, or brings it back when all of it is archived: one write. */
export function archiveChange(chats: readonly Pick<ChatRow, "roomId">[], allArchived: boolean): SettingsChange {
  return { type: "archiveAll", rooms: chats.map((c) => c.roomId), archived: !allArchived };
}

/** Hides the selection, or shows it when all of it is hidden: one write. */
export function hideChange(chats: readonly Pick<ChatRow, "roomId" | "mergedRoomIds">[], allHidden: boolean): SettingsChange {
  return { type: "hide", rooms: chats.flatMap(roomsOf), hidden: !allHidden };
}

/** Snoozes the selection until `at`, each chat under its own name: one write. */
export function snoozeChange(chats: readonly Pick<ChatRow, "roomId" | "name">[], at: number): SettingsChange {
  return { type: "setReminders", chats: chats.map((c) => ({ room: c.roomId, name: c.name })), at, snooze: true };
}

/** Every room of the selected chats, for one mute or unmute call (the timed mutes' end is written once). */
export function mutedRooms(chats: readonly Pick<ChatRow, "roomId" | "mergedRoomIds">[]): string[] {
  return [...new Set(chats.flatMap(roomsOf))];
}

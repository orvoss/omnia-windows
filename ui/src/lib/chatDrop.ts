// What dropping dragged chats on a part of the chat list does. Pure, so it can be tested; the dragging itself is in
// chatDrag.ts.
//
// Not here: reordering. The list's order is newest message first (pinned first), for the pinned circles too, on the
// phone and here, and Matrix's favourite tag order isn't written or read by either; the folders' array order is only
// the order of the folder menus. Dragging to reorder would change nothing you can see.

import { canSelect } from "./chatSelection";
import type { ListRow } from "./folderOpen";

/** Where a drag is over: a folder (its row, or one of its chats), the pinned circles, or the plain list. */
export type DropTarget = { kind: "folder"; id: string } | { kind: "pinned" } | { kind: "list" };

export type DropAction =
  | { kind: "addToFolder"; folder: string; rooms: string[] }
  | { kind: "pin"; rooms: string[] }
  | { kind: "removeFromFolder"; rooms: string[] };

/** Every room of the chat: a merged chat's other rooms too. */
const roomsOf = ({ row }: ListRow) => [row.roomId, ...row.mergedRoomIds];

/**
 * What dropping `items` on `target` does, or null when it does nothing (the target then doesn't light up):
 * - on a folder: the chats not in it yet move into it (the menu's Add / Move to folder),
 * - on the pinned circles: the chats that aren't pinned get pinned (a chat in a folder isn't offered: its pin would
 *   not show as a circle),
 * - on the plain list: the chats that are in a folder leave it.
 * Folders and invites can't be dragged.
 */
export function dropAction(items: readonly ListRow[], target: DropTarget): DropAction | null {
  const chats = items.filter((i) => canSelect(i.row));
  const pick = (test: (i: ListRow) => boolean) => chats.filter(test).flatMap(roomsOf);
  if (target.kind === "folder") {
    const rooms = pick((i) => i.parent !== target.id);
    return rooms.length > 0 ? { kind: "addToFolder", folder: target.id, rooms } : null;
  }
  if (target.kind === "pinned") {
    const rooms = pick((i) => i.parent === null && !i.row.pinned);
    return rooms.length > 0 ? { kind: "pin", rooms } : null;
  }
  const rooms = pick((i) => i.parent !== null);
  return rooms.length > 0 ? { kind: "removeFromFolder", rooms } : null;
}

/** The chats a drag from `row` carries: all the selected chats when it is one of them, else just this one. */
export function dragItems(row: ListRow, selected: ReadonlySet<string>, listed: readonly ListRow[]): ListRow[] {
  if (!canSelect(row.row)) return [];
  if (!selected.has(row.row.id)) return [row];
  return listed.filter((i) => selected.has(i.row.id) && canSelect(i.row));
}

/** The label by the pointer. */
export function dragLabel(items: readonly ListRow[]): string {
  return items.length === 1 ? items[0].row.name : `${items.length} chats`;
}

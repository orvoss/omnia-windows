// The right-click menu of a chat or a folder row: the phone's chat menu items. Each item is one
// command to the core; if it fails, the core's sentence shows as a toast. Items that need a choice (a folder, a
// reminder time) are submenus, opened beside the item.

import { quickReminderTimes } from "./chatList";
import { SHORTCUT_HINTS } from "./chatShortcuts";
import { startSelecting } from "./chatSelection";
import { isBridged } from "./chatInfo";
import { core, type ChatRow, type SettingsChange } from "./core";
import { reminderTime } from "./format";
import { formatMuteEnd, MUTE_DURATIONS, mutedUntil } from "./mutes";
import { askForChats, askForMerge, askForName, askForTime, askToConfirm, attempt, openContextMenu, pickPicture, showError, showToast, type MenuItem } from "./overlays";
import { showPane } from "./panes";
import { personMenuItems } from "./personMenu";
import { openRoom, session } from "./session";

const item = (label: string, onSelect: () => void, danger = false, hint?: string): MenuItem => ({ kind: "item", label, onSelect, danger, hint });
const separator: MenuItem = { kind: "separator" };
/** A submenu: the items without the caption that repeats the item's own label (the menus are also opened on their own, with one). */
const submenu = (label: string, items: MenuItem[], hint?: string): MenuItem => ({
  kind: "submenu",
  label,
  items: items[0]?.kind === "caption" ? items.slice(1) : items,
  hint,
});

type Folder = { id: string; name: string; rooms: string[]; muted: boolean; pinned: boolean };

/** Every room of the row: a merged chat's other rooms too. */
export function roomIds(row: ChatRow): string[] {
  return [row.roomId, ...row.mergedRoomIds];
}

/** The synced folders. */
export function folders(): Folder[] {
  return (session.settings.folders as { folders?: Folder[] } | undefined)?.folders ?? [];
}

/** The folder any of the rooms is in. */
function folderOf(ids: string[]): Folder | undefined {
  return folders().find((f) => f.rooms.some((r) => ids.includes(r)));
}

/** Whether omnia has its own name or photo for the chat. */
function hasOverride(roomId: string): boolean {
  const rooms = (session.settings.chat_overrides as { rooms?: Record<string, { name?: string | null; avatar?: string | null }> } | undefined)?.rooms;
  const o = rooms?.[roomId];
  return !!(o && (o.name || o.avatar));
}

const change = (c: SettingsChange) => attempt(core.changeSettings(c));

/** Whether the row has anything unread (what "Mark as read" clears). */
export function hasUnread(row: ChatRow): boolean {
  return row.unread > 0 || row.mentions > 0 || row.notifications > 0 || row.markedUnread;
}

/** Marks the chat read when it has anything new, else unread (the menu item, the hover button and Ctrl+U). */
export function toggleRead(row: ChatRow): void {
  attempt(core.setRead(roomIds(row), hasUnread(row)));
}

/** Archives the chat, or takes it out of the archive. */
export function toggleArchive(row: Pick<ChatRow, "roomId" | "archived">): void {
  change({ type: "archive", room: row.roomId, archived: !row.archived });
}

export function togglePinned(row: ChatRow): void {
  attempt(core.setPinned(roomIds(row), !row.pinned));
}

/** Unmutes a muted chat; mutes any other one for good (the length choices are in the Mute submenu). */
export function toggleMuted(row: ChatRow): void {
  attempt(row.muted ? core.setMuted(roomIds(row), false) : core.setMuted(roomIds(row), true, "always"));
}

/** Opens the snooze times as a menu at `at`. */
export function openSnoozeMenu(row: ChatRow, at: { x: number; y: number }): void {
  openContextMenu({ ...at, items: snoozeItems(row) });
}

/** Whether the chat takes the shortcuts and the hover buttons: a chat, not a folder or an invite. */
export function canAct(row: Pick<ChatRow, "folder" | "invited">): boolean {
  return !row.folder && !row.invited;
}

/** The items for a chat row. */
export function chatMenuItems(row: ChatRow): MenuItem[] {
  const ids = roomIds(row);
  if (row.invited) {
    return [
      item("Accept", () => attempt(core.join(row.roomId))),
      item("Decline", () => attempt(core.leave(ids)), true),
    ];
  }
  const inHiddenView = session.selection().view === "hidden";
  const folder = folderOf(ids);
  const until = mutedUntil(row);
  // The phone's order and groups: read/unread, pin, mute; then archive, low priority, folder, reminder, hide; then
  // the chat's own name and photo, merging and its settings; then report and leave.
  const items: MenuItem[] = [
    item("Select", () => startSelecting(row)),
    item(hasUnread(row) ? "Mark as read" : "Mark as unread", () => toggleRead(row), false, SHORTCUT_HINTS.toggleRead),
    item(row.pinned ? "Unpin" : "Pin", () => togglePinned(row), false, SHORTCUT_HINTS.pin),
    row.muted
      ? item(until !== null ? `Unmute (muted until ${formatMuteEnd(until)})` : "Unmute", () => toggleMuted(row), false, SHORTCUT_HINTS.mute)
      : submenu("Mute", muteItems(ids)),
    separator,
    item(row.archived ? "Unarchive" : "Archive", () => toggleArchive(row), false, SHORTCUT_HINTS.archive),
    item(row.lowPriority ? "Remove from low priority" : "Low priority", () => attempt(core.setLowPriority(ids, !row.lowPriority))),
    submenu(folder ? "Move to another folder" : "Add to folder", folderItems(ids, folder)),
  ];
  if (folder) items.push(item(`Remove from ${folder.name}`, () => change({ type: "removeFromFolder", rooms: ids })));
  items.push(
    submenu(row.reminderAt !== null && !row.snoozed ? "Change reminder" : "Remind me", reminderItems(row)),
    // A snooze hides the chat until then (or a new message), then brings it back unread at the top; a chat has one
    // reminder or one snooze.
    submenu(row.snoozed && row.reminderAt !== null ? `Snoozed until ${reminderTime(row.reminderAt)}` : "Snooze", snoozeItems(row), SHORTCUT_HINTS.snooze),
    item(inHiddenView ? "Show" : "Hide", () => change({ type: "hide", rooms: ids, hidden: !inHiddenView })),
    separator,
    item("Rename for omnia…", () =>
      askForName({
        title: "Rename for omnia",
        label: "Name",
        initial: row.name,
        confirm: "Rename",
        onSubmit: (name) => change({ type: "setChatName", room: row.roomId, name }),
      }),
    ),
    item("Change photo for omnia…", () => changePhoto(row.roomId)),
  );
  if (hasOverride(row.roomId)) items.push(item("Reset name and photo", () => change({ type: "resetChat", room: row.roomId })));
  items.push(item("Merge with another chat…", () => openMergePicker(row)));
  if (row.mergedRoomIds.length > 0) items.push(item("Unmerge", () => change({ type: "unmerge", room: row.roomId })));
  items.push(item("Settings", () => openChatSettings(row)), separator);
  // A bridged chat is on another network, where the homeserver can't act on a report.
  if (!isBridged(row)) {
    items.push(
      item("Report…", () =>
        askForName({
          title: `Report ${row.name}?`,
          label: "Why (optional)",
          initial: "",
          confirm: "Report",
          optional: true,
          onSubmit: (reason) => core.reportChat(row.roomId, reason || null).then(() => showToast("Reported to omnia's server"), showError),
        }),
      ),
    );
  }
  items.push(
    item("Leave", () =>
      askToConfirm({
        title: `Leave ${row.name}?`,
        text: "You'll stop getting its messages. On a bridged network this may also leave the chat there.",
        confirm: "Leave",
        danger: true,
        onConfirm: () => attempt(core.leave(ids)),
      }),
      true,
    ),
  );
  return items;
}

/** The mute menu: an hour, 8 hours, a week or always. */
export function muteItems(ids: string[]): MenuItem[] {
  return [
    { kind: "caption", label: "Mute" },
    ...MUTE_DURATIONS.map(({ duration, label }) =>
      item(label, () => attempt(core.setMuted(ids, true, duration)), false, duration === "always" ? SHORTCUT_HINTS.mute : undefined),
    ),
  ];
}

/** Opens the chat's details (its settings) beside it. */
export async function openChatSettings(row: Pick<ChatRow, "roomId">): Promise<void> {
  try {
    await openRoom(row.roomId);
    showPane({ kind: "details" });
  } catch (e) {
    showError(e);
  }
}

/** Where a selection of chats goes: the folders, and a new one (for a submenu, so without a caption). `done` runs first. */
export function moveToFolderItems(ids: string[], done?: () => void): MenuItem[] {
  return folderItems(ids, undefined, done).slice(1);
}

/** Opens the merge picker for the chat of `row`. */
export function openMergePicker(row: Pick<ChatRow, "roomId" | "name">) {
  askForMerge({ room: row.roomId, name: row.name });
}

/** The reminder menu: the quick times, a date and time picker, and clearing it. */
export function reminderItems(row: Pick<ChatRow, "roomId" | "name" | "reminderAt" | "snoozed">, now = Date.now()): MenuItem[] {
  const set = (at: number | null) => change({ type: "setReminder", room: row.roomId, name: at === null ? null : row.name, at });
  // A snooze's time isn't a reminder's: the picker starts an hour from now and there's nothing here to clear.
  const reminderAt = row.snoozed ? null : row.reminderAt;
  const items: MenuItem[] = [{ kind: "caption", label: "Remind me" }];
  for (const { label, at } of quickReminderTimes(now)) items.push(item(label, () => set(at)));
  items.push(
    item("Pick a date and time…", () =>
      askForTime({ title: "Remind me", initial: reminderAt ?? now + 60 * 60 * 1000, confirm: "Set reminder", onSubmit: set }),
    ),
  );
  if (reminderAt !== null) items.push(separator, item("Clear reminder", () => set(null)));
  return items;
}

/** The snooze menu: the quick times, a date and time picker, and unsnoozing. */
export function snoozeItems(row: Pick<ChatRow, "roomId" | "name" | "reminderAt" | "snoozed">, now = Date.now()): MenuItem[] {
  const set = (at: number | null) =>
    change({ type: "setReminder", room: row.roomId, name: at === null ? null : row.name, at, snooze: at !== null });
  const items: MenuItem[] = [{ kind: "caption", label: "Snooze" }];
  for (const { label, at } of quickReminderTimes(now)) items.push(item(label, () => set(at)));
  items.push(
    item("Pick a date and time…", () =>
      askForTime({ title: "Snooze", initial: (row.snoozed ? row.reminderAt : null) ?? now + 60 * 60 * 1000, confirm: "Snooze", onSubmit: set }),
    ),
  );
  if (row.snoozed) items.push(separator, item("Unsnooze", () => set(null)));
  return items;
}

/** The folder menu: every other folder, and a new one. */
function folderItems(ids: string[], current: Folder | undefined, done?: () => void): MenuItem[] {
  const items: MenuItem[] = [{ kind: "caption", label: current ? "Move to" : "Add to" }];
  for (const f of folders()) {
    if (f.id !== current?.id) {
      items.push(
        item(f.name, () => {
          done?.();
          change({ type: "addToFolder", folder: f.id, rooms: ids });
        }),
      );
    }
  }
  items.push(
    separator,
    item("New folder…", () => {
      done?.();
      askForName({
        title: "New folder",
        label: "Folder name",
        initial: "",
        confirm: "Create",
        onSubmit: (name) => change({ type: "createFolder", name, rooms: ids }),
      });
    }),
  );
  return items;
}

/** Picks a picture, uploads it to omnia's server and makes it the chat's photo in omnia only. */
async function changePhoto(roomId: string) {
  try {
    const bytes = await pickPicture();
    if (!bytes) return;
    const mxcUrl = await core.uploadPicture(bytes);
    await core.changeSettings({ type: "setChatPhoto", room: roomId, mxcUrl });
  } catch (e) {
    showError(e);
  }
}

/** Picks chats to add to a folder (those already in it start ticked; unticking takes them out). */
export function editFolderChats(folderId: string, name: string) {
  const inFolder = folders().find((f) => f.id === folderId)?.rooms ?? [];
  askForChats({
    title: `Chats in ${name}`,
    confirm: "Done",
    selected: inFolder,
    onSubmit: (chats) => {
      const picked = chats.flatMap(roomIds);
      const added = picked.filter((r) => !inFolder.includes(r));
      const removed = inFolder.filter((r) => !picked.includes(r));
      // One after the other: both rewrite the whole `folders` event.
      attempt(
        (async () => {
          if (added.length > 0) await core.changeSettings({ type: "addToFolder", folder: folderId, rooms: added });
          if (removed.length > 0) await core.changeSettings({ type: "removeFromFolder", rooms: removed });
        })(),
      );
    },
  });
}

/** The items for a folder row (or the open folder's header menu). */
export function folderMenuItems(row: Pick<ChatRow, "name" | "pinned" | "muted"> & { folder: { id: string } }, hasUnreadChats: boolean): MenuItem[] {
  const folder = row.folder.id;
  const rooms = () => folders().find((f) => f.id === folder)?.rooms ?? [];
  const inHiddenView = session.selection().view === "hidden";
  const items: MenuItem[] = [];
  if (hasUnreadChats) items.push(item("Mark as read", () => attempt(core.setRead(rooms(), true))));
  items.push(
    item("Add or remove chats…", () => editFolderChats(folder, row.name)),
    item("Rename…", () =>
      askForName({
        title: "Rename folder",
        label: "Folder name",
        initial: row.name,
        confirm: "Rename",
        onSubmit: (name) => change({ type: "renameFolder", folder, name }),
      }),
    ),
    item(row.pinned ? "Unpin" : "Pin", () => change({ type: "pinFolder", folder, pinned: !row.pinned })),
    item(row.muted ? "Unmute" : "Mute", () => change({ type: "muteFolder", folder, muted: !row.muted })),
    item(inHiddenView ? "Show" : "Hide", () => change({ type: "hideFolder", folder, hidden: !inHiddenView })),
    separator,
    item(
      "Delete folder",
      () =>
        askToConfirm({
          title: `Delete ${row.name}?`,
          text: "Its chats go back to the inbox. Nothing is deleted from the chats themselves.",
          confirm: "Delete",
          danger: true,
          onConfirm: () => change({ type: "deleteFolder", folder }),
        }),
      true,
    ),
  );
  return items;
}

/** `contextmenu` handler for a row (also what the Menu key and Shift+F10 trigger). */
export function openChatMenu(event: MouseEvent, row: ChatRow) {
  event.preventDefault();
  const at = { x: event.clientX, y: event.clientY };
  // In People a row is a person: their own menu.
  if (row.person && session.selection().view === "people") return openContextMenu({ ...at, items: personMenuItems({ ...row, person: row.person }) });
  const items = row.folder ? folderMenuItems({ ...row, folder: row.folder }, hasUnread(row)) : chatMenuItems(row);
  openContextMenu({ ...at, items });
}

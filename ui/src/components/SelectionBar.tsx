import { createEffect, createMemo } from "solid-js";
import { core, type ChatRow } from "../lib/core";
import { moveToFolderItems, roomIds } from "../lib/chatMenu";
import { quickReminderTimes } from "../lib/chatList";
import { allSelected, archiveChange, hiddenRoomsOf, hideChange, isSelecting, mutedRooms, selection, selectionFacts, snoozeChange, stopSelecting, toggleSelectAll } from "../lib/chatSelection";
import { MUTE_DURATIONS } from "../lib/mutes";
import type { MuteDuration } from "../lib/core";
import { askForTime, attempt, openContextMenu, type MenuItem } from "../lib/overlays";
import { session } from "../lib/session";
import { listedChats } from "../lib/folderOpen";
import { Icon } from "./Icon";

/**
 * Replaces the chat list's top bar while chats are being selected (omnia-android's `OmniaChatSelectionTopBar`): a
 * count, read/unread, pin, archive, and a menu with mute (for an hour, 8 hours, a week or always), snooze, move to
 * folder, low priority and hide. Each action is the chat menu's, then the selection ends; what is kept in account data
 * (archive, hide, snooze, a timed mute) is written once for all the selected chats.
 */
export function SelectionBar() {
  const chats = createMemo(() => {
    const ids = selection();
    const seen = new Set<string>();
    return listedChats(session.pinned, session.rooms).filter((r) => ids.includes(r.id) && !seen.has(r.id) && seen.add(r.id));
  });
  const hidden = () =>
    hiddenRoomsOf(
      session.settings.hidden as { rooms?: string[]; folders?: string[] } | undefined,
      (session.settings.folders as { folders?: { id: string; rooms: string[] }[] } | undefined)?.folders,
    );
  // Every chat the list can show (a folder's too), for Select All.
  const everyChat = createMemo(() => listedChats(session.pinned, session.rooms));
  const everySelected = () => allSelected(everyChat(), selection());
  const facts = createMemo(() => selectionFacts(chats(), hidden()));
  // Chats that left the list (archived, hidden, merged away) drop out of the selection; with none left it ends.
  createEffect(() => {
    if (isSelecting() && chats().length === 0 && (session.roomsLoaded() || session.rooms.length > 0)) stopSelecting();
  });

  /** Ends the selection, then does `action` for the chats that were selected. */
  function finish(action: (chats: ChatRow[]) => Promise<unknown>) {
    const picked = chats();
    stopSelecting();
    attempt(action(picked));
  }
  const eachChat = (call: (chat: ChatRow) => Promise<unknown>) => async (picked: ChatRow[]) => {
    // One after the other: archiving rewrites the whole `archived` event.
    for (const chat of picked) await call(chat);
  };

  const toggleRead = () => finish(eachChat((c) => core.setRead(roomIds(c), facts().markAsRead)));
  const togglePinned = () => finish(eachChat((c) => core.setPinned(roomIds(c), !facts().allPinned)));
  const unmute = () => finish((picked) => core.setMuted(mutedRooms(picked), false));
  const mute = (duration: MuteDuration) => finish((picked) => core.setMuted(mutedRooms(picked), true, duration));
  const snooze = (at: number) => finish((picked) => core.changeSettings(snoozeChange(picked, at)));
  const toggleArchived = () => {
    const change = archiveChange(chats(), facts().allArchived);
    finish(() => core.changeSettings(change));
  };
  const toggleLowPriority = () => {
    const low = !facts().allLowPriority;
    finish(eachChat((c) => core.setLowPriority(roomIds(c), low)));
  };
  const toggleHidden = () => {
    const change = hideChange(chats(), facts().allHidden);
    finish(() => core.changeSettings(change));
  };

  function more(e: MouseEvent) {
    const at = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const f = facts();
    const ids = chats().flatMap(roomIds);
    const items: MenuItem[] = [
      f.allMuted
        ? { kind: "item", label: "Unmute", onSelect: unmute }
        : {
            kind: "submenu",
            label: "Mute",
            items: MUTE_DURATIONS.map(({ duration, label }): MenuItem => ({ kind: "item", label, onSelect: () => mute(duration) })),
          },
      {
        kind: "submenu",
        label: "Snooze",
        items: [
          ...quickReminderTimes(Date.now()).map(({ label, at: time }): MenuItem => ({ kind: "item", label, onSelect: () => snooze(time) })),
          {
            kind: "item",
            label: "Pick a date and time…",
            onSelect: () => askForTime({ title: "Snooze", initial: Date.now() + 60 * 60 * 1000, confirm: "Snooze", onSubmit: snooze }),
          },
        ],
      },
      { kind: "submenu", label: "Move to folder", items: moveToFolderItems(ids, stopSelecting) },
      { kind: "item", label: f.allLowPriority ? "Not low priority" : "Low priority", onSelect: toggleLowPriority },
      { kind: "item", label: f.allHidden ? "Show" : "Hide", onSelect: toggleHidden },
    ];
    openContextMenu({ x: at.left, y: at.bottom, items });
  }

  return (
    <header class="inbox-header selection-bar">
      <button class="icon-button" aria-label="Stop selecting" title="Stop selecting (Esc)" onClick={stopSelecting}>
        <Icon name="close" size={20} />
      </button>
      <h1 class="inbox-title">{chats().length} selected</h1>
      <button
        class="icon-button"
        style={{ width: "auto", padding: "0 8px", "font-size": "13px", "white-space": "nowrap" }}
        aria-label={everySelected() ? "Deselect all" : "Select all"}
        title={everySelected() ? "Deselect all" : "Select all"}
        onClick={() => toggleSelectAll(everyChat())}
      >
        {everySelected() ? "Deselect all" : "Select all"}
      </button>
      <button
        class="icon-button"
        aria-label={facts().markAsRead ? "Mark as read" : "Mark as unread"}
        title={facts().markAsRead ? "Mark as read" : "Mark as unread"}
        onClick={toggleRead}
      >
        <Icon name={facts().markAsRead ? "check" : "bell"} size={20} />
      </button>
      <button class="icon-button" aria-label={facts().allPinned ? "Unpin" : "Pin"} title={facts().allPinned ? "Unpin" : "Pin"} onClick={togglePinned}>
        <Icon name="pin" size={20} filled={facts().allPinned} />
      </button>
      <button
        class="icon-button"
        aria-label={facts().allArchived ? "Unarchive" : "Archive"}
        title={facts().allArchived ? "Unarchive" : "Archive"}
        onClick={toggleArchived}
      >
        <Icon name="archive" size={20} />
      </button>
      <button class="icon-button" aria-label="More actions" title="More actions" onClick={more}>
        ⋯
      </button>
    </header>
  );
}

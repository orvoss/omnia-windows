// The chat header's ⋮ menu (omnia-android's OmniaChatMenu, with Element's items that fit).

import { core, type ChatRow } from "./core";
import { nsfwMode, toggleNsfw } from "./nsfw";
import { showDeletedAndHidden, toggleShowDeletedAndHidden } from "./messageVisibility";
import { askToConfirm, attempt, openContextMenu, type MenuItem } from "./overlays";
import { isMerged, showSendViaBar, toggleSendViaBar } from "./merged";
import { openMergePicker } from "./chatMenu";
import { showPane } from "./panes";
import { openTopMessages } from "./topMessages";
import { openChatSearch } from "./chatInfo";
import { closeRoom } from "./session";
import { isRoomTranslated, toggleChatTranslation } from "./translation";
import { openChatThemePicker } from "./chatTheme";
import { linkedChat, linkedMenuLabel, openLinkedChat } from "./linkedChat";

/** What the open chat's menu needs of its row; a folder or an invite is never merged. */
export type HeaderRoom = Pick<ChatRow, "roomId" | "name" | "isDm"> & Partial<Pick<ChatRow, "mergedRoomIds" | "folder" | "invited">>;

export function chatMenuItems(room: HeaderRoom): MenuItem[] {
  const canMerge = !room.folder && !room.invited;
  const merged = isMerged({ mergedRoomIds: room.mergedRoomIds ?? [] });
  const item = (label: string, onSelect: () => void, danger = false): MenuItem => ({ kind: "item", label, onSelect, danger });
  return [
    item("Chat details", () => showPane({ kind: "details" })),
    item("Search", () => openChatSearch({ roomId: room.roomId, mergedRoomIds: room.mergedRoomIds ?? [] })),
    item("Pinned messages", () => showPane({ kind: "pinned" })),
    item("Threads", () => showPane({ kind: "threads" })),
    item("Top messages", openTopMessages),
    item("Polls", () => showPane({ kind: "polls" })),
    item("Notifications", () => showPane({ kind: "details" })),
    item("Chat theme…", () => openChatThemePicker(room.roomId)),
    item(isRoomTranslated(room.roomId) ? "Stop translating" : "Translate chat", () => attempt(toggleChatTranslation(room.roomId))),
    // A Telegram channel's discussion group, or a discussion group's channel.
    ...((linked) => (linked ? [item(linkedMenuLabel(linked), () => openLinkedChat(linked))] : []))(linkedChat()),
    ...(merged ? [item(showSendViaBar() ? "Hide Send via bar" : "Show Send via bar", toggleSendViaBar)] : []),
    ...(canMerge ? [item("Merge with another chat…", () => openMergePicker(room))] : []),
    { kind: "separator" },
    { kind: "item", label: "NSFW mode", checked: nsfwMode(), onSelect: toggleNsfw },
    { kind: "item", label: "Show deleted and hidden messages", checked: showDeletedAndHidden(), onSelect: toggleShowDeletedAndHidden },
    { kind: "separator" },
    item("Mark as unread", () => attempt(core.setRead([room.roomId], false))),
    item(
      "Leave chat",
      () =>
        askToConfirm({
          title: `Leave ${room.name}?`,
          text: "You'll stop getting its messages. On a bridged network this may also leave the chat there.",
          confirm: "Leave",
          danger: true,
          onConfirm: () => core.leave([room.roomId]).then(closeRoom, (e) => attempt(Promise.reject(e))),
        }),
      true,
    ),
  ];
}

/** Opens the menu under the button at `box`. */
export function openChatMenu(room: HeaderRoom, box: DOMRect) {
  openContextMenu({ x: box.right, y: box.bottom + 6, align: "right", items: chatMenuItems(room) });
}

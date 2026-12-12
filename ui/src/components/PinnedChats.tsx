import { For, Show } from "solid-js";
import type { ChatRow } from "../lib/core";
import { badgeText } from "../lib/format";
import { openRoom, session } from "../lib/session";
import { isFolderOpen, setFolderOpen } from "../lib/folderOpen";
import { canDropOn, dropHover } from "../lib/chatDrag";
import { openChatMenu } from "../lib/chatMenu";
import { isSelected, isSelecting, toggleSelected } from "../lib/chatSelection";
import { cleanLayout } from "../lib/layoutStyle";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { wheelScrollsSideways } from "../lib/sideScroll";
import "./PinnedChats.css";

/**
 * Pinned chats as circles above the list, like Beeper (omnia-android's `OmniaPinnedChats`): the name below, a ring
 * round a chat with something unread, a count badge and its latest message in a bubble over the top of the circle.
 * The core sends none outside the plain inbox.
 */
export function PinnedChats() {
  // While chats are dragged and none is pinned yet, an empty row is there to drop them on (the circles only exist in the
  // plain inbox).
  const sel = () => session.selection();
  const emptyTarget = () => session.pinned.length === 0 && sel().view === "inbox" && !sel().network && sel().filters.length === 0 && canDropOn({ kind: "pinned" });
  return (
    <Show when={session.pinned.length > 0 || emptyTarget()}>
      <div
        class="pinned"
        classList={{ "drop-over": dropHover()?.kind === "pinned", empty: session.pinned.length === 0 }}
        ref={wheelScrollsSideways}
        role="list"
        aria-label="Pinned chats"
        data-drop-pinned
      >
        <For each={session.pinned}>{(chat) => <PinnedChat chat={chat} />}</For>
        <Show when={session.pinned.length === 0}>
          <span class="pinned-hint">Drop here to pin</span>
        </Show>
      </div>
    </Show>
  );
}

function PinnedChat(props: { chat: ChatRow }) {
  const hasNew = () => props.chat.unread > 0 || props.chat.mentions > 0 || props.chat.markedUnread;
  // A muted chat still shows what's new, but in grey and without the ring.
  const ring = () => hasNew() && !props.chat.muted;
  const count = () => (props.chat.muted ? "" : badgeText(props.chat.notifications, 0));
  // Beeper's look shows an unread chat's latest message in a bubble over its circle, in place of the count; the clean
  // layout has no bubble.
  const bubble = () => (!cleanLayout() && hasNew() && !props.chat.muted && props.chat.preview ? props.chat.preview.text : null);
  return (
    <button
      class="pinned-chat"
      classList={{ selected: !props.chat.folder && session.openRoomId() === props.chat.roomId, open: !!props.chat.folder && isFolderOpen(props.chat.folder.id), new: hasNew(), picked: isSelected(props.chat.id) }}
      role="listitem"
      title={props.chat.folder ? `${props.chat.name} (${isFolderOpen(props.chat.folder.id) ? "click to close" : "click to open"})` : props.chat.name}
      aria-expanded={props.chat.folder ? isFolderOpen(props.chat.folder.id) : undefined}
      onClick={(e) => {
        if (e.ctrlKey || e.metaKey || e.shiftKey || isSelecting()) return toggleSelected(props.chat);
        // A pinned folder is a circle too (with the folder icon): it opens the folder in the list (its row goes first,
        // and the list scrolls to the top to show it), or closes it again.
        const folder = props.chat.folder;
        if (folder) {
          const open = !isFolderOpen(folder.id);
          setFolderOpen(folder.id, open);
          if (open) document.querySelector(".room-list")?.scrollTo({ top: 0 });
        }
        else openRoom(props.chat.roomId).catch((e) => console.warn(e));
      }}
      onContextMenu={(e) => openChatMenu(e, props.chat)}
    >
      <Show when={bubble()}>{(text) => <span class="pinned-bubble">{text()}</span>}</Show>
      <span class="pinned-ring" classList={{ ring: ring() }}>
        <Avatar id={props.chat.id} name={props.chat.name} avatar={props.chat.avatar} size={52} network={props.chat.network} folder={!!props.chat.folder} />
        <Show when={isSelected(props.chat.id)}>
          <span class="row-check" aria-label="Selected">
            <Icon name="check" size={24} />
          </span>
        </Show>
      </span>
      <Show when={hasNew() && !bubble()}>
        <span class="pinned-badge" classList={{ muted: props.chat.muted, dot: !count() }}>
          {count()}
        </span>
      </Show>
      <span class="pinned-name">{props.chat.name}</span>
    </button>
  );
}

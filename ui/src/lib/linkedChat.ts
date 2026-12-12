// A Telegram channel and its discussion group, connected like in Telegram (and Nagram XF): the channel's floating
// Discuss button opens the group (with the group's unread count), the group's header names its channel, each one's ⋮
// menu opens the other, and a group's copies of channel posts link back to the post. From omnia's server
// (`telegram-reactions`' `/linked`, through the core, which remembers chats that aren't Telegram's and asks no more).
// A linked chat that isn't bridged opens in Telegram. Port of omnia-android's `OmniaTelegramLinkedChat`.

import { createResource, createRoot, createSignal } from "solid-js";
import { core } from "./core";
import { showError, showToast } from "./overlays";
import { openRoom, openRoomAt, session } from "./session";
import type { TgChannelPost, TgLinkedChat } from "./telegram";
import { openTelegramLink } from "./telegramActions";

const [tick, setTick] = createSignal(0);

/** The open chat's linked Telegram chat; asked again when `refreshLinkedChat` is called (its unread count). */
const linked = createRoot(() => {
  const [resource] = createResource(
    () => {
      const id = session.openRoomId();
      return id ? { id, tick: tick() } : null;
    },
    async ({ id }) => ({ id, chat: await core.telegramLinkedChat(id).catch(() => null) }),
  );
  return resource;
});

/** Asks for the open chat's linked chat again: its unread count changed. */
export function refreshLinkedChat() {
  setTick((t) => t + 1);
}

/** The open chat's linked chat, or null. */
export function linkedChat(): TgLinkedChat | null {
  const found = linked.latest;
  return found && found.id === session.openRoomId() ? found.chat : null;
}

/** The ⋮ menu's name for the linked chat. */
export function linkedMenuLabel(chat: Pick<TgLinkedChat, "isGroup">): string {
  return chat.isGroup ? "Discussion group" : "Linked channel";
}

/** Opens the linked chat: in omnia when it's bridged, else in Telegram. */
export function openLinkedChat(chat: TgLinkedChat): void {
  if (chat.room) openRoom(chat.room).catch(() => (chat.link ? openTelegramLink(chat.link) : showError("Couldn't open the chat.")));
  else if (chat.link) openTelegramLink(chat.link);
  else showToast("The linked chat isn't bridged, and Telegram has no link for it.");
}

/** "View in channel": opens the channel post a discussion group's copy came from, in Telegram if it isn't bridged. */
export function openChannelPost(post: TgChannelPost): void {
  if (post.room && post.eventId) {
    openRoomAt(post.room, post.eventId).catch((e) => (post.link ? openTelegramLink(post.link) : showError(e)));
  } else if (post.room) {
    openRoom(post.room).catch(showError);
  } else if (post.link) {
    openTelegramLink(post.link);
  }
}

/** Whether "View in channel" can go anywhere. */
export function canOpenChannelPost(post: TgChannelPost | null | undefined): post is TgChannelPost {
  return !!post && (!!post.eventId || !!post.link || !!post.room);
}

/** The Discuss button's count: "999+" past 999. */
export function unreadBadge(count: number): string {
  return count > 999 ? "999+" : String(count);
}

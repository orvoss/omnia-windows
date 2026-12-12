import { For, Show } from "solid-js";
import type { EventEntry } from "../lib/core";
import { FOOTER_COMMENTERS, footerLabel } from "../lib/comments";
import { canOpenChannelPost, openChannelPost } from "../lib/linkedChat";
import { telegramAvatarUrl } from "../lib/media";
import { closePane, pane, showPane } from "../lib/panes";
import { session } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";

/**
 * The bottom of a Telegram post's bubble, joined to it like Telegram's: a line, then the latest commenters' pictures
 * (overlapping), "12 comments" (or "Leave a comment"), an unread dot and ›, opening the comments beside the chat. A
 * discussion group's copy of a channel post gets "View in channel" there instead. Port of omnia-android's
 * `OmniaWithCommentsFooter`.
 */
export function TelegramPostFooter(props: { entry: EventEntry; roomId: string | null }) {
  const eventId = () => props.entry.eventId;
  const extras = () => (eventId() ? session.telegramExtras[eventId()!] : undefined);
  const count = () => extras()?.comments;
  // A merged chat's message is in its own room.
  const postRoom = () => props.entry.roomId ?? props.roomId;
  const commenters = () => ((count() ?? 0) > 0 ? (extras()?.commenters ?? []).slice(0, FOOTER_COMMENTERS) : []);
  const isOpen = () => {
    const p = pane();
    return p?.kind === "comments" && p.eventId === eventId();
  };

  function openComments() {
    const room = postRoom();
    if (!room || !eventId()) return;
    if (isOpen()) closePane();
    else showPane({ kind: "comments", eventId: eventId()!, roomId: room });
  }

  return (
    <Show
      when={count() !== undefined && count() !== null && postRoom()}
      fallback={
        <Show when={canOpenChannelPost(extras()?.channelPost) && extras()!.channelPost}>
          {(post) => (
            <button class="tg-post-footer" onClick={() => openChannelPost(post())}>
              <Icon name="reply" size={18} />
              <span class="tg-post-footer-label">View in channel</span>
              <Icon name="chevronRight" size={18} />
            </button>
          )}
        </Show>
      }
    >
      <button class="tg-post-footer" classList={{ open: isOpen() }} onClick={openComments}>
        <Show when={commenters().length > 0} fallback={<Icon name="thread" size={18} />}>
          <span class="tg-commenters" style={{ width: `${24 + 17 * (commenters().length - 1)}px` }}>
            <For each={commenters()}>
              {(peer, i) => (
                <span class="tg-commenter" style={{ left: `${17 * i()}px` }}>
                  <Avatar id={peer.id} name={peer.name} size={24} src={telegramAvatarUrl(peer.id)} />
                </span>
              )}
            </For>
          </span>
        </Show>
        <span class="tg-post-footer-label">{footerLabel(count() ?? 0)}</span>
        <Show when={extras()?.commentsUnread}>
          <span class="tg-unread-dot" aria-label="New comments" />
        </Show>
        <Icon name="chevronRight" size={18} />
      </button>
    </Show>
  );
}

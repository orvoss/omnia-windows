import { createEffect, createMemo, createResource, onCleanup, onMount } from "solid-js";
import { core, type EventEntry, type MessageActions, type TimelineEntry } from "../lib/core";
import {
  availability,
  copyTextOf,
  deleteTitle,
  isSelectingMessages,
  removableEntries,
  selectedEntries,
  selectedMessages,
  stopSelectingMessages,
} from "../lib/messageSelection";
import { askForChats, askToConfirm, attempt, showError, showToast } from "../lib/overlays";
import { session } from "../lib/session";
import { copy } from "./Message";
import { Icon } from "./Icon";

/**
 * Replaces the chat's header while messages are selected (omnia-android's `OmniaMessageSelectionTopBar`): close, "N
 * selected", and Copy, Forward and Delete, each greyed out unless it applies to the whole selection. Copy and Delete
 * leave the selection. Esc ends it.
 */
export function MessageSelectionBar(props: { rows: () => TimelineEntry[] }) {
  const entries = createMemo<EventEntry[]>(() => selectedEntries(props.rows(), selectedMessages()));
  // What the network and the chat's rules allow is asked of the core for each selected message.
  const [actions] = createResource(
    () => {
      const gen = session.generation();
      const list = entries();
      return gen !== null && list.length > 0 ? { gen, ids: list.map((e) => e.id) } : null;
    },
    async ({ gen, ids }): Promise<MessageActions[]> => {
      try {
        return await Promise.all(ids.map((id) => core.messageActions(gen, id)));
      } catch {
        return [];
      }
    },
  );
  const can = createMemo(() => availability(entries(), actions.latest ?? []));

  // Messages that left the timeline drop out of the selection; with none left it ends.
  createEffect(() => {
    if (isSelectingMessages() && entries().length === 0 && session.timeline.length > 0) stopSelectingMessages();
  });
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && isSelectingMessages()) {
        e.preventDefault();
        e.stopPropagation();
        stopSelectingMessages();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });

  function copySelected() {
    if (!can().canCopy) return;
    copy(copyTextOf(entries()));
    stopSelectingMessages();
  }

  function forwardSelected() {
    const gen = session.generation();
    const picked = entries();
    if (!can().canForward || gen === null) return;
    askForChats({
      title: "Forward to",
      confirm: "Forward",
      selected: [],
      onSubmit: (chats) => {
        if (chats.length === 0) return;
        const rooms = chats.map((c) => c.roomId);
        stopSelectingMessages();
        attempt(
          (async () => {
            // Oldest first, so they arrive in order.
            for (const e of picked) await core.forwardMessage(gen, e.id, rooms);
            showToast(chats.length === 1 ? `Forwarded to ${chats[0].name}` : `Forwarded to ${chats.length} chats`);
          })(),
        );
      },
    });
  }

  function deleteSelected() {
    const gen = session.generation();
    const all = entries();
    // Only the messages that can be removed are deleted; the rest are skipped.
    const picked = removableEntries(all, actions.latest ?? []);
    if (!can().canDelete || gen === null || picked.length === 0) return;
    askToConfirm({
      title: deleteTitle(picked.length, all.length),
      text:
        picked.length < all.length
          ? "The ones you can delete are removed for everyone in the chat. The rest stay. This can't be undone."
          : "They are removed for everyone in the chat. This can't be undone.",
      confirm: "Delete",
      danger: true,
      onConfirm: () => {
        stopSelectingMessages();
        (async () => {
          for (const e of picked) await core.removeMessage(gen, e.id);
        })().catch(showError);
      },
    });
  }

  return (
    <header class="chat-header selection-bar">
      <button class="icon-button" aria-label="Stop selecting" title="Stop selecting (Esc)" onClick={stopSelectingMessages}>
        <Icon name="close" size={20} />
      </button>
      <span class="chat-title selection-count" aria-live="polite">
        {entries().length} selected
      </span>
      <button class="icon-button" aria-label="Copy" title="Copy" disabled={!can().canCopy} onClick={copySelected}>
        <Icon name="copy" size={20} />
      </button>
      <button class="icon-button" aria-label="Forward" title="Forward" disabled={!can().canForward} onClick={forwardSelected}>
        <Icon name="send" size={20} />
      </button>
      <button class="icon-button" aria-label="Delete" title="Delete" disabled={!can().canDelete} onClick={deleteSelected}>
        <Icon name="trash" size={20} />
      </button>
    </header>
  );
}

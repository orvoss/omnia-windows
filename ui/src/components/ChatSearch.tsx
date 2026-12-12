import { For, Show, onMount } from "solid-js";
import { chatSearch, loadMoreChat, setChatQuery } from "../lib/chatSearch";
import { listTime } from "../lib/format";
import { showError } from "../lib/overlays";
import { highlight } from "../lib/search";
import { openRoomAt } from "../lib/session";
import { Icon } from "./Icon";
import "./ChatSearch.css";

/**
 * The side pane's search over the open chat (Ctrl+F, or Search in the chat's ⋮ menu and the details): the chat's
 * messages from this computer's index and omnia's server, newest first, with the words marked. More load as the list
 * scrolls. A click focuses the message in the chat.
 */
export function ChatSearch() {
  let input!: HTMLInputElement;
  onMount(() => {
    input.focus();
    input.select();
  });

  function onScroll(e: Event) {
    const list = e.currentTarget as HTMLElement;
    if (list.scrollTop + list.clientHeight > list.scrollHeight - 200) void loadMoreChat();
  }

  return (
    <div class="chat-search">
      <div class="chat-search-field">
        <Icon name="search" size={18} />
        <input
          ref={input}
          spellcheck={false}
          placeholder="Search this chat"
          aria-label="Search this chat"
          value={chatSearch.query()}
          onInput={(e) => setChatQuery(e.currentTarget.value)}
        />
        <Show when={chatSearch.loading()}>
          <span class="spinner small" />
        </Show>
      </div>
      <div class="chat-search-results" onScroll={onScroll}>
        <For each={chatSearch.results()}>
          {(result) => (
            <button class="chat-search-row" onClick={() => openRoomAt(result.chatRoomId, result.eventId).catch(showError)}>
              <span class="chat-search-top">
                <span class="chat-search-sender">{result.own ? "You" : result.senderName}</span>
                <span class="chat-search-time">{listTime(result.timestamp)}</span>
              </span>
              <span class="chat-search-body">
                <For each={highlight(result.body, chatSearch.query())}>{(part) => (part.hit ? <mark>{part.text}</mark> : part.text)}</For>
              </span>
            </button>
          )}
        </For>
        <Show when={chatSearch.error()}>
          <p class="chat-search-note error">{chatSearch.error()}</p>
        </Show>
        <Show when={!chatSearch.query().trim()}>
          <p class="chat-search-note">Type a word or phrase to find messages in this chat.</p>
        </Show>
        <Show when={!chatSearch.error() && chatSearch.end() && !chatSearch.loading() && chatSearch.query().trim() && chatSearch.results().length === 0}>
          <p class="chat-search-note">No messages found. Try other words or just the start of a word.</p>
        </Show>
      </div>
    </div>
  );
}

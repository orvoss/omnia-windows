import { For, Show, createEffect, createSignal, on, onCleanup } from "solid-js";
import type { ChatRow } from "../lib/core";
import { listTime } from "../lib/format";
import { formatShortcut } from "../lib/platform";
import { openChatSearch } from "../lib/chatInfo";
import { overlays, showError } from "../lib/overlays";
import {
  closeSearch,
  highlight,
  loadMore,
  matchesHidden,
  openSearch,
  search,
  searchEverywhere,
  setQuery,
  switchTab,
  type MessageResult,
} from "../lib/search";
import { openRoom, openRoomAt, selectView, session } from "../lib/session";
import { listedChats } from "../lib/folderOpen";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import "./Search.css";

/** The open chat's row, if a chat is open and in the list. */
function openChatRow(): ChatRow | undefined {
  const id = session.openRoomId();
  return id ? listedChats(session.pinned, session.rooms).find((r) => r.roomId === id) : undefined;
}

/**
 * Search (Ctrl+K: chats, Ctrl+Shift+F: messages in every chat): chats by name, omnia's names too, and messages from this
 * computer's index and the server's search, with each chat's network badge. Arrows move, Enter opens, Esc closes.
 */
export function Search() {
  function onKeyDown(e: KeyboardEvent) {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    const key = e.key.toLowerCase();
    if (key !== "k" && key !== "f") return;
    // Ctrl+K and Ctrl+F; Ctrl+Shift+F is the search of every chat's messages.
    if (e.shiftKey && key !== "f") return;
    // Not over a dialog of its own (sign-in, settings…).
    if (overlays.dialog() || document.querySelector(".dialog-backdrop:not(.search-backdrop)")) return;
    e.preventDefault();
    if (key === "k") return openSearch("chats");
    if (e.shiftKey) return openSearch("messages", null);
    // Ctrl+F in a chat searches that chat in the side pane; with none open it searches every chat's messages.
    const row = openChatRow();
    if (row) openChatSearch(row);
    else openSearch("messages", null);
  }
  window.addEventListener("keydown", onKeyDown);
  onCleanup(() => window.removeEventListener("keydown", onKeyDown));

  return (
    <Show when={search.open()}>
      <SearchWindow />
    </Show>
  );
}

function SearchWindow() {
  const [selected, setSelected] = createSignal(0);
  let input: HTMLInputElement | undefined;
  let list: HTMLDivElement | undefined;
  const chatTab = () => search.tab() === "chats";
  /** Rows the arrows move over: chats then "Search messages", or messages. */
  const count = () => (chatTab() ? search.chats().length + (showHidden() ? 1 : 0) + (search.query().trim() ? 1 : 0) : search.messages().length);
  /** "Hidden chats" is offered after the chats when the query asks for it, then "Search messages". */
  const showHidden = () => chatTab() && matchesHidden(search.query());
  const hiddenAt = () => search.chats().length;
  const moreAt = () => search.chats().length + (showHidden() ? 1 : 0);
  createEffect(on([search.tab, search.chats, () => search.messages().length === 0], () => setSelected(0)));
  createEffect(on(search.tab, () => input?.focus()));
  createEffect(
    on(selected, (i) => list?.querySelector(`[data-index="${i}"]`)?.scrollIntoView({ block: "nearest" }), { defer: true }),
  );

  function openChat(chat: ChatRow) {
    closeSearch();
    openRoom(chat.roomId).catch(showError);
  }
  function openHidden() {
    closeSearch();
    selectView("hidden");
  }
  function openMessage(result: MessageResult) {
    closeSearch();
    openRoomAt(result.chatRoomId, result.eventId).catch(showError);
  }
  function choose(i: number) {
    if (chatTab()) {
      const chat = search.chats()[i];
      if (chat) openChat(chat);
      else if (showHidden() && i === hiddenAt()) openHidden();
      else if (search.query().trim()) switchTab("messages");
    } else {
      const result = search.messages()[i];
      if (result) openMessage(result);
    }
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeSearch();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = count();
      if (n) setSelected((selected() + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(selected());
    } else if (e.key === "Tab" && !e.ctrlKey) {
      e.preventDefault();
      switchTab(chatTab() ? "messages" : "chats");
    }
  }

  function onScroll() {
    if (!list || chatTab()) return;
    if (list.scrollTop + list.clientHeight > list.scrollHeight - 200) void loadMore();
  }

  return (
    <div class="dialog-backdrop search-backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeSearch()}>
      <div class="search-window" role="dialog" aria-label="Search" onKeyDown={onKeyDown}>
        <div class="search-field">
          <Icon name="search" size={18} />
          <input
            ref={input}
            autofocus
            spellcheck={false}
            placeholder={chatTab() ? "Jump to a chat" : search.scope() ? `Search messages in ${search.scope()!.name}` : "Search messages"}
            value={search.query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
            aria-label="Search"
          />
          <Show when={search.loading()}>
            <span class="spinner small" />
          </Show>
        </div>
        <div class="search-tabs" role="tablist">
          <button role="tab" aria-selected={chatTab()} classList={{ picked: chatTab() }} onClick={() => switchTab("chats")}>
            Chats <kbd>{formatShortcut("Ctrl+K")}</kbd>
          </button>
          <button role="tab" aria-selected={!chatTab()} classList={{ picked: !chatTab() }} onClick={() => switchTab("messages")}>
            Messages <kbd>{formatShortcut("Ctrl+Shift+F")}</kbd>
          </button>
          <Show when={!chatTab() && search.scope()}>
            {(scope) => (
              <span class="search-scope">
                In {scope().name}
                <button class="icon-button" aria-label="Search every chat" title="Search every chat" onClick={searchEverywhere}>
                  <Icon name="close" size={14} />
                </button>
              </span>
            )}
          </Show>
        </div>
        <div class="search-results" ref={list} onScroll={onScroll}>
          <Show
            when={chatTab()}
            fallback={
              <>
                <For each={search.messages()}>
                  {(result, i) => (
                    <button
                      class="search-row"
                      classList={{ selected: selected() === i() }}
                      data-index={i()}
                      onMouseMove={() => setSelected(i())}
                      onClick={() => openMessage(result)}
                    >
                      <Avatar id={result.chatRoomId} name={result.chatName} avatar={result.chatAvatar} network={result.network} size={36} />
                      <span class="search-row-text">
                        <span class="search-row-top">
                          <span class="search-row-name">{result.chatName}</span>
                          <span class="search-row-time">{listTime(result.timestamp)}</span>
                        </span>
                        <span class="search-row-body">
                          <Show when={!result.isDm || result.own}>
                            <span class="search-row-sender">{result.own ? "You" : result.senderName}: </span>
                          </Show>
                          <For each={highlight(result.body, search.query())}>
                            {(part) => (part.hit ? <mark>{part.text}</mark> : part.text)}
                          </For>
                        </span>
                      </span>
                    </button>
                  )}
                </For>
                <Show when={search.error()}>
                  <p class="search-empty error">{search.error()}</p>
                </Show>
                <Show when={!search.error() && search.end() && !search.loading() && search.query().trim() && search.messages().length === 0}>
                  <p class="search-empty">No messages found</p>
                </Show>
                <Show when={!search.query().trim()}>
                  <p class="search-empty">
                    Finds messages this computer has seen, and every message of unencrypted chats on omnia's server.
                  </p>
                </Show>
              </>
            }
          >
            <Show when={!search.query().trim() && search.chats().length}>
              <div class="search-caption">Recent</div>
            </Show>
            <For each={search.chats()}>
              {(chat, i) => (
                <button
                  class="search-row"
                  classList={{ selected: selected() === i() }}
                  data-index={i()}
                  onMouseMove={() => setSelected(i())}
                  onClick={() => openChat(chat)}
                >
                  <Avatar id={chat.id} name={chat.name} avatar={chat.avatar} network={chat.network} size={36} />
                  <span class="search-row-text">
                    <span class="search-row-name">
                      <For each={highlight(chat.name, search.query())}>{(part) => (part.hit ? <mark>{part.text}</mark> : part.text)}</For>
                    </span>
                  </span>
                </button>
              )}
            </For>
            <Show when={showHidden()}>
              <button
                class="search-row search-more"
                classList={{ selected: selected() === hiddenAt() }}
                data-index={hiddenAt()}
                onMouseMove={() => setSelected(hiddenAt())}
                onClick={openHidden}
              >
                <span class="search-more-icon">
                  <Icon name="inbox" size={18} />
                </span>
                <span>Hidden chats</span>
              </button>
            </Show>
            <Show when={search.query().trim()}>
              <button
                class="search-row search-more"
                classList={{ selected: selected() === moreAt() }}
                data-index={moreAt()}
                onMouseMove={() => setSelected(moreAt())}
                onClick={() => switchTab("messages")}
              >
                <span class="search-more-icon">
                  <Icon name="search" size={18} />
                </span>
                <span>Search messages for “{search.query().trim()}”</span>
              </button>
            </Show>
          </Show>
        </div>
      </div>
    </div>
  );
}

import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";
import { core, type Contact } from "../lib/core";
import {
  addChatRequested,
  addPerson,
  addablePeople,
  canMergePerson,
  chatLabel,
  closeContact,
  contactAnchor,
  notThisPerson,
  personEntry,
  personName,
  personPhone,
  takeAddRequest,
} from "../lib/people";
import { mergeContact, renameContact, separateChat } from "../lib/personMenu";
import { attempt, openContextMenu, showError } from "../lib/overlays";
import { openRoom, session } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import "./ContactCard.css";

/**
 * A person's contact card (the phone's contact sheet), shown in the side pane (where chat details goes) when a person of
 * People is clicked: their name and number, every network's chat (each opens; its ⋮ has "Not this person") and Message,
 * Rename, Merge and "Add a chat", which correct People's guesses (synced as `contacts`). The side pane's X and Esc close
 * it; it also goes when the list stops showing the person (another view, or they were hidden).
 */
export function ContactCard() {
  const [adding, setAdding] = createSignal(false);
  const [query, setQuery] = createSignal("");
  const entry = createMemo(() => personEntry(session.rooms, contactAnchor()));

  // Another person starts at their card, not the picker; the menu's "Add a chat" starts at the picker.
  createEffect(
    on(
      () => [contactAnchor(), addChatRequested()] as const,
      ([anchor, requested], previous) => {
        if (requested) {
          setAdding(true);
          setQuery("");
          takeAddRequest();
        } else if (!previous || previous[0] !== anchor) {
          setAdding(false);
          setQuery("");
        }
      },
    ),
  );
  // A person who's gone from the list (hidden, or in another view) has no card.
  createEffect(() => {
    if (session.roomsLoaded() && !entry()) closeContact();
  });

  return (
    <Show when={entry()}>
      {(current) => {
        const person = () => current().person;
        const name = () => personName(current(), person());
        const others = () => addablePeople(session.rooms, current(), query());

        function message() {
          const newest = person().chats[0];
          if (newest) openRoom(newest.roomId).catch(showError);
        }

        function openChat(roomId: string) {
          openRoom(roomId).catch(showError);
        }

        function chatOptions(e: MouseEvent, roomId: string) {
          e.preventDefault();
          e.stopPropagation();
          const separate = notThisPerson(person(), roomId);
          const target = (e.currentTarget as HTMLElement).getBoundingClientRect();
          openContextMenu({
            x: e.type === "contextmenu" ? e.clientX : target.left,
            y: e.type === "contextmenu" ? e.clientY : target.bottom,
            items: separate
              ? [{ kind: "item", label: "Not this person", onSelect: () => separateChat(person(), roomId) }]
              : [{ kind: "caption", label: "Their only chat" }],
          });
        }

        function add(other: Contact) {
          setAdding(false);
          setQuery("");
          attempt(core.changeSettings(addPerson(person(), other)));
        }

        return (
          <div class="contact-card" aria-label={adding() ? `Add to ${name()}` : name()}>
            <Show
              when={!adding()}
              fallback={
                <div
                  onKeyDown={(e) => {
                    if (e.key !== "Escape") return;
                    // Back to the card first; the side pane's Esc closes it from there.
                    e.stopPropagation();
                    setAdding(false);
                  }}
                >
                  <header class="contact-header">
                    <button class="icon-button" aria-label="Back" title="Back" onClick={() => setAdding(false)}>
                      <Icon name="back" size={20} />
                    </button>
                    <h3>Add to {name()}</h3>
                  </header>
                  <label class="picker-search">
                    <Icon name="search" size={16} />
                    <input placeholder="Search people" aria-label="Search people" value={query()} onInput={(e) => setQuery(e.currentTarget.value)} autofocus />
                  </label>
                  <div class="picker-list">
                    <Show when={others().length === 0}>
                      <p>{query().trim() ? "Nobody matches." : "No one else to add."}</p>
                    </Show>
                    <For each={others()}>
                      {(other) => (
                        <button class="picker-row" onClick={() => add(other.person!)}>
                          <Avatar id={other.id} name={other.name} avatar={other.avatar} size={36} networks={other.person!.chats.flatMap((c) => c.networks)} />
                          <span class="picker-name">{other.name}</span>
                        </button>
                      )}
                    </For>
                  </div>
                </div>
              }
            >
              <div class="contact-hero">
                <Avatar id={current().id} name={name()} avatar={current().avatar} size={72} networks={person().chats.flatMap((c) => c.networks)} />
                <h3 class="contact-name selectable">{name()}</h3>
                <Show when={personPhone(person())}>{(phone) => <div class="contact-phone selectable">{phone()}</div>}</Show>
              </div>
              <div class="contact-actions">
                <button class="button" onClick={message}>
                  Message
                </button>
                <button class="button quiet" onClick={() => renameContact(current(), person())}>
                  Rename
                </button>
                <Show when={canMergePerson(person())}>
                  <button class="button quiet" onClick={() => void mergeContact(person())}>
                    Merge
                  </button>
                </Show>
              </div>
              <div class="contact-section">Chats</div>
              <div class="picker-list contact-chats">
                <For each={person().chats}>
                  {(chat) => (
                    <div class="contact-chat" onContextMenu={(e) => chatOptions(e, chat.roomId)}>
                      <button class="picker-row" onClick={() => openChat(chat.roomId)}>
                        <span class="contact-chat-badges">
                          <For each={chat.networks}>{(network) => <NetworkBadge network={network} size={24} />}</For>
                        </span>
                        <span class="picker-name">
                          {chatLabel(chat)}
                          <Show when={chat.networks.length > 0 && chat.name !== name()}>
                            <small class="contact-chat-name"> {chat.name}</small>
                          </Show>
                        </span>
                      </button>
                      <button class="icon-button" aria-label="Chat options" title="Chat options" onClick={(e) => chatOptions(e, chat.roomId)}>
                        ⋮
                      </button>
                    </div>
                  )}
                </For>
              </div>
              <button class="button quiet contact-add" onClick={() => setAdding(true)}>
                <Icon name="plus" size={16} /> Add a chat
              </button>
              <p class="contact-footer">omnia puts chats together by phone number, then by name when only one person has it. Add a chat or use ⋮ to correct it.</p>
            </Show>
          </div>
        );
      }}
    </Show>
  );
}

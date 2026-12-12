import { onEscape } from "../lib/overlays";
import { For, Show, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { core, errorText, type FoundPerson } from "../lib/core";
import { openRoom } from "../lib/session";
import { SEARCH_DEBOUNCE_MS, canMessage, contactDetail, contactName, fieldHint, networkName, typedRowLabel } from "../lib/newChat";
import type { BridgeContact, NewChatNetwork } from "../lib/core";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";

/** Waits this long after typing stops before asking the server. */
const SEARCH_DELAY_MS = 250;

/** Searches the server's user directory as the user types. */
function usePeopleSearch() {
  const [query, setQuery] = createSignal("");
  const [term, setTerm] = createSignal("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  const [people] = createResource(term, (q) => (q.trim() ? core.searchPeople(q) : Promise.resolve([] as FoundPerson[])));
  function type(q: string) {
    setQuery(q);
    clearTimeout(timer);
    timer = setTimeout(() => setTerm(q), SEARCH_DELAY_MS);
  }
  return { query, type, people };
}

/**
 * New chat on a network (the phone's "New chat on a network"): pick a network, type a number or username, and message
 * a contact or what was typed; the bridge starts the chat when there is none. Shown when the server has the provision
 * service. `onBack` goes back to the plain New chat.
 */
function NetworkChat(props: { networks: NewChatNetwork[]; onBack: () => void; run: (action: () => Promise<string>) => Promise<void>; busy: boolean }) {
  // With one network there's nothing to choose.
  const [picked, setPicked] = createSignal<NewChatNetwork | null>(props.networks.length === 1 ? props.networks[0] : null);
  const [query, setQuery] = createSignal("");
  const [term, setTerm] = createSignal("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  let field: HTMLInputElement | undefined;
  const [contacts] = createResource(picked, (n) => (n ? core.newChatContacts(n.network).catch(() => [] as BridgeContact[]) : []));
  const [people] = createResource(
    () => (picked() && contacts.state === "ready" ? { network: picked()!.network, term: term() } : null),
    (k) => core.newChatPeople(k.network, k.term),
  );
  const searching = () => query().trim() !== term().trim() || people.loading;
  function type(text: string) {
    setQuery(text);
    clearTimeout(timer);
    timer = setTimeout(() => setTerm(text), SEARCH_DEBOUNCE_MS);
  }
  function choose(network: NewChatNetwork | null) {
    setPicked(network);
    setQuery("");
    setTerm("");
    clearTimeout(timer);
    queueMicrotask(() => field?.focus());
  }
  onCleanup(() => clearTimeout(timer));
  const back = () => (picked() && props.networks.length > 1 ? choose(null) : props.onBack());
  const start = (typed: string | null, contact: BridgeContact | null) => {
    const network = picked();
    if (network && !props.busy) void props.run(() => core.startNetworkChat(network.network, typed, contact));
  };
  return (
    <>
      <div class="status-title with-back">
        <button type="button" class="icon-button small" aria-label="Back" title="Back" onClick={back}>
          <Icon name="back" size={18} />
        </button>
        <Show when={picked()} fallback="Choose a network">
          {(n) => <>New chat on {networkName(n())}</>}
        </Show>
      </div>
      <Show
        when={picked()}
        fallback={
          <div class="picker-list">
            <For each={props.networks}>
              {(n) => (
                <button type="button" class="picker-row" onClick={() => choose(n)}>
                  <NetworkBadge network={n.network} size={32} outline={false} />
                  <span class="picker-name">{networkName(n)}</span>
                </button>
              )}
            </For>
          </div>
        }
      >
        {(network) => (
          <>
            <label class="picker-search">
              <Icon name="search" size={18} />
              <input
                ref={(el) => {
                  field = el;
                  queueMicrotask(() => el.focus());
                }}
                placeholder={fieldHint(network())}
                aria-label={fieldHint(network())}
                inputMode={network().phone ? "tel" : "text"}
                spellcheck={false}
                autocomplete="off"
                value={query()}
                onInput={(e) => type(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key !== "Enter") return;
                  e.preventDefault();
                  if (query().trim()) start(query(), null);
                }}
              />
            </label>
            <div class="picker-list">
              <Show when={query().trim()}>
                <button type="button" class="picker-row" disabled={props.busy} onClick={() => start(query(), null)}>
                  <NetworkBadge network={network().network} size={32} outline={false} />
                  <span class="picker-name">{typedRowLabel(query())}</span>
                </button>
              </Show>
              <Show when={(people() ?? []).length > 0}>
                <div class="settings-note">{query().trim() ? "People" : "Contacts"}</div>
              </Show>
              <For each={people()}>
                {(person) => (
                  <button type="button" class="picker-row" disabled={props.busy || !canMessage(person)} onClick={() => start(null, person)}>
                    <Avatar id={person.mxid ?? person.id ?? contactName(person)} name={contactName(person)} avatar={person.avatarUrl} size={32} />
                    <span class="picker-name">
                      {contactName(person)}
                      <Show when={contactDetail(person)}>
                        <small class="picker-sub">{contactDetail(person)}</small>
                      </Show>
                    </span>
                  </button>
                )}
              </For>
              <Show when={searching() && query().trim().length >= 2}>
                <p class="settings-note">Searching {networkName(network())}…</p>
              </Show>
              <Show when={props.busy}>
                <p class="settings-note">Starting chat…</p>
              </Show>
            </div>
          </>
        )}
      </Show>
    </>
  );
}

function PersonRow(props: { person: FoundPerson; onClick: () => void; picked?: boolean }) {
  return (
    <button type="button" class="picker-row" onClick={props.onClick} aria-selected={props.picked}>
      <Avatar id={props.person.userId} name={props.person.name ?? props.person.userId} avatar={props.person.avatar} size={32} />
      <span class="picker-name">
        {props.person.name ?? props.person.userId}
        <Show when={props.person.name}>
          <small class="picker-sub">{props.person.userId}</small>
        </Show>
      </span>
      <Show when={props.picked !== undefined}>
        <span class="picker-check" classList={{ on: props.picked }}>
          <Show when={props.picked}>
            <Icon name="check" size={14} />
          </Show>
        </span>
      </Show>
    </button>
  );
}

/**
 * New chat: find someone (the people in your chats, on any network, the server's directory, or a Matrix ID typed in
 * full) and open your chat with them, starting one if there's none (a bridge starts it on its network when its person
 * is invited), or make a new room. Like the phone, new rooms and chats aren't encrypted.
 */
export function NewChat(props: { onClose: () => void }) {
  const [mode, setMode] = createSignal<"chat" | "room" | "network">("chat");
  // The networks a chat with someone new can start on: none unless the server has the provision service.
  const [networks] = createResource(() => core.newChatNetworks().catch(() => [] as NewChatNetwork[]));
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const search = usePeopleSearch();
  const [name, setName] = createSignal("");
  const [topic, setTopic] = createSignal("");
  const [invites, setInvites] = createSignal<FoundPerson[]>([]);
  let input!: HTMLInputElement;
  onMount(() => input.focus());

  async function run(action: () => Promise<string>) {
    setBusy(true);
    setError(null);
    try {
      const roomId = await action();
      props.onClose();
      await openRoom(roomId);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const toggleInvite = (p: FoundPerson) =>
    setInvites((list) => (list.some((x) => x.userId === p.userId) ? list.filter((x) => x.userId !== p.userId) : [...list, p]));

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <form
        class="dialog picker new-chat"
        role="dialog"
        aria-label={mode() === "room" ? "New room" : "New chat"}
        onKeyDown={onEscape(props.onClose)}
        onSubmit={(e) => {
          e.preventDefault();
          if (mode() === "room" && name().trim()) run(() => core.createRoom(name(), topic(), invites().map((p) => p.userId)));
        }}
      >
        <Show when={mode() === "network"}>
          <NetworkChat networks={networks() ?? []} onBack={() => setMode("chat")} run={run} busy={busy()} />
        </Show>
        <Show when={mode() !== "network"}>
          <h2>{mode() === "chat" ? "New chat" : "New room"}</h2>
        </Show>
        <Show when={mode() === "room"}>
          <input
            class="field"
            ref={input}
            placeholder="Room name"
            aria-label="Room name"
            value={name()}
            onInput={(e) => setName(e.currentTarget.value)}
          />
          <input class="field" placeholder="Topic (optional)" aria-label="Topic" value={topic()} onInput={(e) => setTopic(e.currentTarget.value)} />
          <Show when={invites().length > 0}>
            <p class="new-chat-invites">Inviting {invites().map((p) => p.name ?? p.userId).join(", ")}</p>
          </Show>
        </Show>
        <Show when={mode() !== "network"}>
        <label class="picker-search">
          <Icon name="search" size={18} />
          <input
            ref={(el) => mode() === "chat" && (input = el)}
            placeholder={mode() === "chat" ? "Name or Matrix ID (@name:server)" : "Invite people (optional)"}
            aria-label="Search people"
            spellcheck={false}
            autocomplete="off"
            value={search.query()}
            onInput={(e) => search.type(e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && mode() === "chat" && e.preventDefault()}
          />
        </label>
        <div class="picker-list">
          <Show when={search.people.error}>
            <p class="error">{errorText(search.people.error)}</p>
          </Show>
          <Show when={search.query().trim() && !search.people.loading && (search.people() ?? []).length === 0}>
            <p>Nobody found. Type someone's full Matrix ID, like @name:matrix.org.</p>
          </Show>
          <For each={search.people()}>
            {(person) =>
              mode() === "chat" ? (
                <PersonRow person={person} onClick={() => !busy() && run(() => core.startDm(person.userId))} />
              ) : (
                <PersonRow person={person} picked={invites().some((p) => p.userId === person.userId)} onClick={() => toggleInvite(person)} />
              )
            }
          </For>
          <Show when={mode() === "chat" && !search.query().trim()}>
            <p class="settings-note">Anyone from your chats, on any network, by name; or someone on Matrix by their full ID.</p>
          </Show>
        </div>
        </Show>
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="dialog-buttons">
          <Show when={mode() === "chat"}>
            <Show when={(networks() ?? []).length > 0}>
              <button type="button" class="button quiet new-chat-room" onClick={() => setMode("network")}>
                <Icon name="plus" size={16} /> New chat on a network
              </button>
            </Show>
            <button type="button" class="button quiet new-chat-room" onClick={() => setMode("room")}>
              <Icon name="plus" size={16} /> New room
            </button>
          </Show>
          <button type="button" class="button quiet" onClick={props.onClose}>
            Cancel
          </button>
          <Show when={mode() === "room"}>
            <button class="button" type="submit" disabled={busy() || !name().trim()}>
              Create
            </button>
          </Show>
        </div>
      </form>
    </div>
  );
}

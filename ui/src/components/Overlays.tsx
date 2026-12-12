import { For, Match, Show, Switch, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { core, errorText, type ChatRow } from "../lib/core";
import { chatNetworks, ownRoomsShown } from "../lib/merged";
import { fromDateTimeInputs, matchingChats, toDateTimeInputs } from "../lib/chatList";
import { geminiCheckMessage, type GeminiKeyCheck } from "../lib/translation";
import {
  closeDialog,
  overlays,
  type ChatPickerState,
  type MergePickerState,
  type ConfirmDialogState,
  type NameDialogState,
  type TimeDialogState,
  type TextDialogState,
  type EmojiPickerState,
  type ChecksDialogState,
  type GeminiKeyDialogState,
  showToast,
  attempt,
  showError,
} from "../lib/overlays";
import { Avatar } from "./Avatar";
import { ContextMenu } from "./ContextMenu";
import { EmojiPicker } from "./EmojiPicker";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import "./Recovery.css"; // the dialog's look
import "./Overlays.css";

/** The right-click menu, the open dialog and the toast, drawn over everything. */
export function Overlays() {
  return (
    <>
      <Show when={overlays.contextMenu()}>{(menu) => <ContextMenu menu={menu()} />}</Show>
      <Show when={overlays.dialog()} keyed>
        {(dialog) => (
          <Switch>
            <Match when={dialog.kind === "name" && dialog}>{(d) => <NameDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "geminiKey" && dialog}>{(d) => <GeminiKeyDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "confirm" && dialog}>{(d) => <ConfirmDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "time" && dialog}>{(d) => <TimeDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "chats" && dialog}>{(d) => <ChatPicker dialog={d()} />}</Match>
            <Match when={dialog.kind === "merge" && dialog}>{(d) => <MergePicker dialog={d()} />}</Match>
            <Match when={dialog.kind === "text" && dialog}>{(d) => <TextDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "emoji" && dialog}>{(d) => <EmojiDialog dialog={d()} />}</Match>
            <Match when={dialog.kind === "checks" && dialog}>{(d) => <ChecksDialog dialog={d()} />}</Match>
          </Switch>
        )}
      </Show>
      <Show when={overlays.toast()}>
        {(t) => (
          <div class="toast" classList={{ error: t().error }} role={t().error ? "alert" : "status"}>
            {t().text}
          </div>
        )}
      </Show>
    </>
  );
}

/** The backdrop and box every dialog shares: Esc and a click outside close it. */
function DialogFrame(props: { onSubmit: (e: SubmitEvent) => void; class?: string; children: any }) {
  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeDialog()}>
      <form
        class={`dialog ${props.class ?? ""}`}
        onSubmit={(e) => {
          e.preventDefault();
          props.onSubmit(e);
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            closeDialog();
          }
        }}
      >
        {props.children}
      </form>
    </div>
  );
}

function Buttons(props: { confirm: string; disabled?: boolean; danger?: boolean; other?: { label: string; onSelect: () => void } }) {
  return (
    <div class="dialog-buttons">
      <button type="button" class="button quiet" onClick={closeDialog}>
        Cancel
      </button>
      <Show when={props.other}>
        {(other) => (
          <button
            type="button"
            class="button quiet"
            onClick={() => {
              closeDialog();
              other().onSelect();
            }}
          >
            {other().label}
          </button>
        )}
      </Show>
      <button class="button" classList={{ danger: props.danger }} type="submit" disabled={props.disabled}>
        {props.confirm}
      </button>
    </div>
  );
}

function NameDialog(props: { dialog: NameDialogState }) {
  const [name, setName] = createSignal(props.dialog.initial);
  let input!: HTMLInputElement;
  onMount(() => {
    input.focus();
    input.select();
  });

  function submit() {
    const value = props.dialog.secret ? name() : name().trim();
    if (!value && !props.dialog.optional) return;
    closeDialog();
    props.dialog.onSubmit(value);
  }

  return (
    <DialogFrame onSubmit={submit}>
      <h2>{props.dialog.title}</h2>
      <input
        class="field"
        ref={input}
        aria-label={props.dialog.label}
        placeholder={props.dialog.label}
        spellcheck={false}
        autocomplete="off"
        type={props.dialog.secret ? "password" : "text"}
        value={name()}
        onInput={(e) => setName(e.currentTarget.value)}
      />
      <Buttons confirm={props.dialog.confirm} disabled={!props.dialog.optional && !name().trim()} />
    </DialogFrame>
  );
}

/** The Gemini key: paste a key and save it (empty removes the saved one), or test it first. A blank field tests the
 * saved key. */
function GeminiKeyDialog(props: { dialog: GeminiKeyDialogState }) {
  const [key, setKey] = createSignal("");
  // The text a test was asked for, and its answer (null while it runs): a test of other text than what's in the field
  // now isn't shown.
  const [test, setTest] = createSignal<{ typed: string; result: GeminiKeyCheck | null } | null>(null);
  let input!: HTMLInputElement;
  onMount(() => input.focus());
  const shown = () => test()?.typed === key() ? test() : null;
  const testing = () => shown() !== null && shown()!.result === null;

  async function run() {
    const typed = key();
    setTest({ typed, result: null });
    let result: GeminiKeyCheck;
    try {
      result = await core.checkGeminiKey(typed);
    } catch (e) {
      result = { kind: "failed", problem: "other", detail: errorText(e) };
    }
    if (test()?.typed === typed) setTest({ typed, result });
  }

  return (
    <DialogFrame
      onSubmit={() => {
        closeDialog();
        props.dialog.onSave(key());
      }}
    >
      <h2>Gemini key</h2>
      <input
        class="field"
        ref={input}
        aria-label="Gemini key"
        placeholder="A free Google AI Studio key (AIza…)"
        spellcheck={false}
        autocomplete="off"
        value={key()}
        onInput={(e) => setKey(e.currentTarget.value)}
      />
      <p class="gemini-note">
        {props.dialog.hasKey
          ? "A key is set. Paste a new one to replace it, or leave this empty and save to remove it."
          : "Get a free key at aistudio.google.com/apikey (no card needed). On the free tier Google may use the texts to improve its models. Telegram translates first; Gemini only when it can't."}
      </p>
      <div class="gemini-test">
        <button type="button" class="button quiet" disabled={testing()} onClick={run}>
          Test key
        </button>
        <Show when={shown()}>
          {(current) => (
            <Show
              when={current().result}
              fallback={<span class="gemini-result">Testing the key…</span>}
            >
              {(result) => {
                const message = () => geminiCheckMessage(result());
                return (
                  <span class="gemini-result selectable" classList={{ good: message().good || result().kind === "works", bad: !message().good && result().kind !== "works" }}>
                    {message().text}
                    <Show when={message().detail && result().kind === "failed"}>
                      <small>Google said: {message().detail}</small>
                    </Show>
                  </span>
                );
              }}
            </Show>
          )}
        </Show>
      </div>
      <Buttons confirm="Save" />
    </DialogFrame>
  );
}

function ConfirmDialog(props: { dialog: ConfirmDialogState }) {
  onMount(() => document.querySelector<HTMLButtonElement>(".dialog button[type=submit]")?.focus());
  return (
    <DialogFrame
      onSubmit={() => {
        closeDialog();
        props.dialog.onConfirm();
      }}
    >
      <h2>{props.dialog.title}</h2>
      <p>{props.dialog.text}</p>
      <Buttons confirm={props.dialog.confirm} danger={props.dialog.danger} other={props.dialog.other} />
    </DialogFrame>
  );
}

function ChecksDialog(props: { dialog: ChecksDialogState }) {
  const [chosen, setChosen] = createSignal<string[]>([...props.dialog.options]);
  onMount(() => document.querySelector<HTMLButtonElement>(".dialog button[type=submit]")?.focus());
  return (
    <DialogFrame
      onSubmit={() => {
        closeDialog();
        props.dialog.onSubmit(props.dialog.options.filter((o) => chosen().includes(o)));
      }}
    >
      <h2>{props.dialog.title}</h2>
      <p>{props.dialog.text}</p>
      <Show when={props.dialog.options.length > 0}>
        <p class="checks-label">{props.dialog.label}</p>
        <div class="checks">
          <For each={props.dialog.options}>
            {(option) => (
              <label class="check-row">
                <input
                  type="checkbox"
                  checked={chosen().includes(option)}
                  onChange={(e) => setChosen((c) => (e.currentTarget.checked ? [...c, option] : c.filter((x) => x !== option)))}
                />
                <span class="selectable">{option}</span>
              </label>
            )}
          </For>
        </div>
      </Show>
      <Buttons confirm={props.dialog.confirm} />
    </DialogFrame>
  );
}

function TimeDialog(props: { dialog: TimeDialogState }) {
  const start = toDateTimeInputs(props.dialog.initial);
  const [date, setDate] = createSignal(start.date);
  const [time, setTime] = createSignal(start.time);
  const at = () => fromDateTimeInputs(date(), time());
  const past = () => {
    const value = at();
    return value !== null && value <= Date.now();
  };
  let first!: HTMLInputElement;
  onMount(() => first.focus());

  function submit() {
    const value = at();
    if (value === null || past()) return;
    closeDialog();
    props.dialog.onSubmit(value);
  }

  return (
    <DialogFrame onSubmit={submit}>
      <h2>{props.dialog.title}</h2>
      <div class="time-fields">
        <input class="field" ref={first} type="date" aria-label="Date" value={date()} onInput={(e) => setDate(e.currentTarget.value)} />
        <input class="field" type="time" aria-label="Time" value={time()} onInput={(e) => setTime(e.currentTarget.value)} />
      </div>
      <Show when={past()}>
        <p class="error">That time has already passed.</p>
      </Show>
      <Buttons confirm={props.dialog.confirm} disabled={at() === null || past()} />
    </DialogFrame>
  );
}

/** At most this many chats are drawn; searching finds the rest. */
const PICKER_LIMIT = 300;

function ChatPicker(props: { dialog: ChatPickerState }) {
  const [chats] = createResource(() => core.everyChat());
  const [query, setQuery] = createSignal("");
  const [selected, setSelected] = createSignal<ReadonlySet<string>>(new Set(props.dialog.selected));
  const matches = createMemo(() => matchingChats(chats() ?? [], query()));
  let search!: HTMLInputElement;
  onMount(() => search.focus());

  function toggle(roomId: string) {
    const next = new Set(selected());
    if (next.has(roomId)) next.delete(roomId);
    else next.add(roomId);
    setSelected(next);
  }

  function submit() {
    const picked = (chats() ?? []).filter((c) => selected().has(c.roomId));
    closeDialog();
    props.dialog.onSubmit(picked);
  }

  return (
    <DialogFrame onSubmit={submit} class="picker">
      <h2>{props.dialog.title}</h2>
      <label class="picker-search">
        <Icon name="search" size={18} />
        <input
          ref={search}
          placeholder="Search chats"
          aria-label="Search chats"
          spellcheck={false}
          autocomplete="off"
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
        />
      </label>
      <div class="picker-list" role="listbox" aria-multiselectable="true">
        <Switch>
          <Match when={chats.error}>
            <p class="error">{errorText(chats.error)}</p>
          </Match>
          <Match when={chats.loading}>
            <p>Loading chats…</p>
          </Match>
          <Match when={matches().length === 0}>
            <p>No chats match.</p>
          </Match>
          <Match when={true}>
            <For each={matches().slice(0, PICKER_LIMIT)}>
              {(chat) => (
                <button
                  type="button"
                  class="picker-row"
                  role="option"
                  aria-selected={selected().has(chat.roomId)}
                  onClick={() => toggle(chat.roomId)}
                >
                  <Avatar id={chat.id} name={chat.name} avatar={chat.avatar} size={32} network={chat.network} />
                  <span class="picker-name">{chat.name}</span>
                  <span class="picker-check" classList={{ on: selected().has(chat.roomId) }}>
                    <Show when={selected().has(chat.roomId)}>
                      <Icon name="check" size={14} />
                    </Show>
                  </span>
                </button>
              )}
            </For>
            <Show when={matches().length > PICKER_LIMIT}>
              <p>Search to find more chats.</p>
            </Show>
          </Match>
        </Switch>
      </div>
      <Buttons confirm={props.dialog.confirm} />
    </DialogFrame>
  );
}

/** How long typing in the merge picker's search waits before asking the core again. */
const SEARCH_DELAY_MS = 200;

/**
 * Merges another chat into this one: the chat's own rooms (to take one out, or unmerge them all), the rooms that look
 * like the same person, then every other chat. Picking a chat merges it and closes. The core filters by the search.
 */
function MergePicker(props: { dialog: MergePickerState }) {
  const [query, setQuery] = createSignal("");
  const [asked, setAsked] = createSignal("");
  /** Bumped after a change, so the lists are asked for again. */
  const [version, setVersion] = createSignal(0);
  const [candidates] = createResource(
    () => [asked(), version()] as const,
    ([text]) => core.mergeCandidates(props.dialog.room, text),
  );
  let search!: HTMLInputElement;
  let timer: number | undefined;
  onMount(() => search.focus());
  onCleanup(() => window.clearTimeout(timer));

  function type(text: string) {
    setQuery(text);
    window.clearTimeout(timer);
    timer = window.setTimeout(() => setAsked(text), SEARCH_DELAY_MS);
  }

  function pick(other: string) {
    closeDialog();
    attempt(core.changeSettings({ type: "merge", room: props.dialog.room, other }));
  }

  function takeOut(room: string) {
    core.changeSettings({ type: "takeOut", room }).then(() => setVersion(version() + 1), showError);
  }

  function unmergeAll() {
    closeDialog();
    attempt(core.changeSettings({ type: "unmerge", room: props.dialog.room }));
  }

  const section = (title: string, rows: ChatRow[]) => (
    <Show when={rows.length > 0}>
      <h3 class="picker-section">{title}</h3>
      <For each={rows.slice(0, PICKER_LIMIT)}>
        {(chat) => (
          <button type="button" class="picker-row" onClick={() => pick(chat.roomId)}>
            <Avatar id={chat.id} name={chat.name} avatar={chat.avatar} size={32} />
            <span class="picker-name">{chat.name}</span>
            <For each={chatNetworks(chat)}>{(network) => <NetworkBadge network={network} size={18} outline={false} />}</For>
          </button>
        )}
      </For>
    </Show>
  );

  return (
    <DialogFrame onSubmit={() => {}} class="picker">
      <h2>Merge {props.dialog.name} with another chat</h2>
      <label class="picker-search">
        <Icon name="search" size={18} />
        <input
          ref={search}
          placeholder="Search chats"
          aria-label="Search chats"
          spellcheck={false}
          autocomplete="off"
          value={query()}
          onInput={(e) => type(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
        />
      </label>
      <div class="picker-list">
        <Switch>
          <Match when={candidates.error}>
            <p class="error">{errorText(candidates.error)}</p>
          </Match>
          <Match when={candidates.latest === undefined}>
            <p>Loading chats…</p>
          </Match>
          <Match when={candidates.latest}>
            {(data) => (
              <>
                <Show when={ownRoomsShown(data())}>
                  <h3 class="picker-section">In this chat</h3>
                  <For each={data().rooms}>
                    {(chat) => (
                      <div class="picker-row static">
                        <Avatar id={chat.id} name={chat.name} avatar={chat.avatar} size={32} />
                        <span class="picker-name">{chat.name}</span>
                        <Show when={chat.network}>{(network) => <NetworkBadge network={network()} size={18} outline={false} />}</Show>
                        <button type="button" class="button quiet picker-take-out" onClick={() => takeOut(chat.roomId)}>
                          Take out
                        </button>
                      </div>
                    )}
                  </For>
                  <div class="picker-unmerge">
                    <button type="button" class="button quiet" onClick={unmergeAll}>
                      Unmerge all
                    </button>
                  </div>
                </Show>
                {section("Suggestions", data().suggestions)}
                {section("Other chats", data().others)}
                <Show when={data().suggestions.length === 0 && data().others.length === 0}>
                  <p>No chats match.</p>
                </Show>
              </>
            )}
          </Match>
        </Switch>
      </div>
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeDialog}>
          Close
        </button>
      </div>
    </DialogFrame>
  );
}

function TextDialog(props: { dialog: TextDialogState }) {
  return (
    <DialogFrame
      class="text-dialog"
      onSubmit={() => {
        navigator.clipboard.writeText(props.dialog.text).then(() => showToast("Copied"), () => showError("Couldn't copy"));
      }}
    >
      <h2>{props.dialog.title}</h2>
      <pre class="source selectable">{props.dialog.text}</pre>
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeDialog}>
          Close
        </button>
        <button class="button" type="submit">
          Copy
        </button>
      </div>
    </DialogFrame>
  );
}

function EmojiDialog(props: { dialog: EmojiPickerState }) {
  return (
    <DialogFrame class="emoji-dialog" onSubmit={() => {}}>
      <h2>{props.dialog.title}</h2>
      <EmojiPicker
        allowed={props.dialog.allowed}
        onSelect={(emoji) => {
          closeDialog();
          props.dialog.onSelect(emoji);
        }}
      />
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeDialog}>
          Cancel
        </button>
      </div>
    </DialogFrame>
  );
}

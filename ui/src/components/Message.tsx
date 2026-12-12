import { For, Show, createSignal, onCleanup } from "solid-js";
import { changeTranslation, isSingle, setSingle, shownTranslation, translatableText } from "../lib/translation";
import { appearance } from "../lib/appearance";
import { core, type EventEntry } from "../lib/core";
import { clock } from "../lib/format";
import {
  MENU_LABELS,
  editableText,
  isMedia,
  messageLink,
  messageMenu,
  quickReactions,
  shieldText,
  showsDelivered,
  showsNotDelivered,
  type MessageMenuAction,
} from "../lib/messages";
import { askForChats, askForName, askToConfirm, askToTick, attempt, openContextMenu, overlays, showError, showText, showToast, type MenuItem } from "../lib/overlays";
import { insertIntoComposer } from "../lib/composerBus";
import { quoted } from "../lib/markdown";
import { badgeNetwork, showNetworks, threadRoom } from "../lib/merged";
import { openThreadPane } from "../lib/panes";
import { refreshPins } from "../lib/pinned";
import { session, setComposerMode } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { isTelegramChat } from "../lib/telegram";
import { chatRowOf, openInTelegram } from "../lib/telegramActions";
import { MessageContent } from "./MessageContent";
import { NetworkBadge } from "./NetworkBadge";
import { favourites } from "../lib/reactionFavourites";
import { canBeSelected, extendMessageSelection, isMessageSelected, isSelectingMessages, startSelectingMessages, toggleMessageSelected } from "../lib/messageSelection";
import { HIDDEN_IN_THREAD, barActions, isMessageKey, isTyping, keyTitle, messageKeyAction } from "../lib/messageKeys";
import { anchorOf, openReactPicker, openReactPopover, reactPopover } from "../lib/reactPopover";
import type { MessageActions } from "../lib/core";
import { cleanLayout } from "../lib/layoutStyle";
import { TelegramButtons } from "./TelegramButtons";
import { TelegramPostFooter } from "./TelegramPostFooter";
import { ReactionBurst, createReactionBurst } from "./ReactionBurst";

/** Copies text and says so. */
export function copy(text: string) {
  navigator.clipboard.writeText(text).then(() => showToast("Copied"), () => showError("Couldn't copy"));
}

function react(entry: EventEntry, key: string, generation?: number | null) {
  const gen = generation === undefined ? session.generation() : generation;
  if (gen !== null) attempt(core.toggleReaction(gen, entry.id, key));
}

/** Asks the core what can be done to the message, then opens its menu at (x, y). */
export async function openMessageMenu(entry: EventEntry, x: number, y: number, roomId: string | null, generation?: number | null, inThreadPane = false) {
  const gen = generation === undefined ? session.generation() : generation;
  if (gen === null) return;
  let actions;
  try {
    actions = await core.messageActions(gen, entry.id);
  } catch (e) {
    showError(e);
    return;
  }
  const items: MenuItem[] = [];
  if (actions.react) {
    items.push({
      kind: "reactions",
      keys: quickReactions(favourites(), actions.allowedReactions),
      chosen: entry.reactions.filter((r) => r.own).map((r) => r.key),
      onSelect: (key) => react(entry, key, gen),
      onMore: () =>
        openReactPicker({ anchor: { left: x, top: y, bottom: y, right: x }, allowed: actions.allowedReactions, onSelect: (key) => react(entry, key, gen) }),
    });
  }
  // Select starts picking messages (Copy, Forward and Delete for all of them); not in the thread pane.
  if (!inThreadPane && canBeSelected(entry)) items.push({ kind: "item", label: "Select", onSelect: () => startSelectingMessages(entry) });
  // The thread pane has no reply bar or edit bar of its own: everything sent there is in the thread already.
  const hiddenInThread = HIDDEN_IN_THREAD;
  for (const action of messageMenu(actions, isTelegramChat(chatRowOf(roomId)) && !!entry.eventId).filter((a) => !(inThreadPane && hiddenInThread.includes(a)))) {
    items.push({
      kind: "item",
      label: MENU_LABELS[action],
      danger: action === "remove",
      onSelect: () => run(action, entry, gen, roomId),
    });
  }
  // One message translated (its text or caption), in any chat, until omnia closes; "Show original" undoes it, and
  // in a translated chat shows the original of someone else's message.
  const text = entry.deleted ? null : translatableText(entry.content);
  if (text) {
    const shown = shownTranslation(roomId, text, entry.own);
    items.push({
      kind: "item",
      label: shown !== null ? "Show original" : "Translate",
      onSelect: () => {
        if (shown === null) setSingle(text, true);
        else if (isSingle(text)) setSingle(text, false);
        else if (roomId) attempt(changeTranslation({ type: "room", room: roomId, on: false }));
      },
    });
  }
  if (items.length > 0) openContextMenu({ x, y, items });
}

/** Does a message action (the menu's items, the hover bar and the message keys). */
export function run(action: MessageMenuAction, entry: EventEntry, gen: number, roomId: string | null) {
  switch (action) {
    case "reply":
      setComposerMode({ kind: "reply", entry });
      break;
    case "quote":
      // The message's text as Markdown quote lines in the composer, with the cursor after them to answer.
      core.messageText(gen, entry.id).then((text) => insertIntoComposer(quoted(text)), showError);
      break;
    case "thread":
      if (entry.eventId) openThreadPane(entry.eventId, threadRoom(entry, roomId));
      break;
    case "pin":
    case "unpin": {
      // In a merged chat, the message's own room.
      const room = entry.roomId ?? roomId;
      if (room && entry.eventId) {
        core
          .pinEvent(room, entry.eventId, action === "pin")
          .then(() => refreshPins(roomId ?? room), showError);
      }
      break;
    }
    case "edit":
      setComposerMode({ kind: "edit", entry });
      break;
    case "copy":
      core.messageText(gen, entry.id).then(copy, showError);
      break;
    case "makeTask":
      core
        .makeTask(gen, entry.id, entry.own ? null : entry.sender, entry.own ? null : entry.senderName, threadRoom(entry, roomId), entry.eventId)
        .then(() => {}, showError);
      break;
    case "copyLink":
      if (roomId && entry.eventId) copy(messageLink(threadRoom(entry, roomId)!, entry.eventId));
      break;
    case "openInTelegram":
      openInTelegram(roomId, entry.eventId);
      break;
    case "forward":
      askForChats({
        title: "Forward to",
        confirm: "Forward",
        selected: [],
        onSubmit: (chats) => {
          if (chats.length === 0) return;
          core
            .forwardMessage(gen, entry.id, chats.map((c) => c.roomId))
            .then(() => showToast(chats.length === 1 ? `Forwarded to ${chats[0].name}` : `Forwarded to ${chats.length} chats`), showError);
        },
      });
      break;
    case "report":
      askForName({
        title: "Report this message?",
        label: "Why (optional)",
        initial: "",
        confirm: "Report",
        optional: true,
        onSubmit: (reason) =>
          core.reportMessage(gen, entry.id, reason || null).then(() => showToast("Reported to omnia's server"), showError),
      });
      break;
    case "reportAd":
      core.adReport(gen, entry.id).then(
        (report) =>
          askToTick({
            title: "Hide ads like this?",
            text: "omnia will hide this message, and messages like it from now on, in every chat.",
            label: "Also hide messages that link to:",
            options: report.links,
            confirm: "Hide",
            onSubmit: (links) =>
              core
                .changeSettings({ type: "reportAd", text: report.text, links, eventId: report.eventId })
                .then(() => showToast("Ad hidden. Messages like it won't show."), () => showError("Couldn't save the ad. Try again.")),
          }),
        showError,
      );
      break;
    case "endPoll":
      askToConfirm({
        title: "End the poll?",
        text: "Nobody can vote after this, and everyone sees the results.",
        confirm: "End poll",
        onConfirm: () => attempt(core.endPoll(gen, entry.id)),
      });
      break;
    case "retry":
      attempt(core.retrySend(gen, entry.id));
      break;
    case "cancel":
      attempt(core.cancelSend(gen, entry.id));
      break;
    case "viewSource":
      core.messageSource(gen, entry.id).then((text) => showText({ title: "Message source", text }), showError);
      break;
    case "remove":
      askToConfirm({
        title: "Remove this message?",
        text: entry.own ? "It's removed for everyone in the chat." : "It's removed for everyone in the chat, as a moderator.",
        confirm: "Remove",
        danger: true,
        onConfirm: () => attempt(core.removeMessage(gen, entry.id)),
      });
      break;
  }
}

/** The message the pointer is over, for the message keys: what to do with it. */
type Hovered = { entry: () => EventEntry; roomId: () => string | null; generation: () => number | null | undefined; inThreadPane: () => boolean };
let hovered: Hovered | null = null;

/**
 * R reply, E edit, F forward, T thread, C copy and Delete remove, on the message under the pointer, while nothing is
 * being typed (the composer, any input) and no menu or dialog is open. What the core says can't be done does nothing.
 */
export function registerMessageKeys(): () => void {
  async function onKeyDown(ev: KeyboardEvent) {
    const target = hovered;
    if (!target || ev.defaultPrevented || isTyping(ev.target as HTMLElement | null) || isSelectingMessages()) return;
    if (overlays.contextMenu() || overlays.dialog() || reactPopover()) return;
    const entry = target.entry();
    const gen = target.generation() === undefined ? session.generation() : target.generation();
    if (gen === null || gen === undefined) return;
    // Only a key that is one of ours is looked into: the core is asked what the message allows.
    if (!isMessageKey(ev, target.inThreadPane())) return;
    ev.preventDefault();
    let actions: MessageActions;
    try {
      actions = await core.messageActions(gen, entry.id);
    } catch {
      return;
    }
    const action = messageKeyAction(ev, entry, actions, target.inThreadPane());
    if (action) run(action, entry, gen, target.roomId());
  }
  window.addEventListener("keydown", onKeyDown);
  return () => window.removeEventListener("keydown", onKeyDown);
}

export function Message(props: {
  entry: EventEntry;
  first: boolean;
  last: boolean;
  showName: boolean;
  roomId: string | null;
  focused: boolean;
  onJump: (eventId: string) => void;
  /** The generation commands on this message take: the chat's (the default) or the thread pane's. */
  generation?: number | null;
  /** Drawn in the thread pane: no reply or thread buttons. */
  inThreadPane?: boolean;
  /** The newest message of the user's in the chat: only that one shows the filled "delivered" check. */
  lastOwn?: boolean;
}) {
  const e = () => props.entry;
  const media = () => isMedia(e().content);
  const bare = () => e().onlyEmoji || e().content.type === "sticker";
  // A new reaction's animation over the bubble.
  const burst = createReactionBurst(e);
  // The clean layout quotes the message inside the reply's bubble (a picture or sticker has no text to put it above).
  const quoteInside = () => cleanLayout() && !media() && !bare();

  function menu(ev: MouseEvent) {
    ev.preventDefault();
    openMessageMenu(e(), ev.clientX, ev.clientY, props.roomId, props.generation, props.inThreadPane);
  }

  // While selecting (or with Ctrl or Shift held) a click picks the message instead of doing what it would do.
  function pick(ev: MouseEvent) {
    if (props.inThreadPane || !(isSelectingMessages() || ev.ctrlKey || ev.metaKey || ev.shiftKey) || !canBeSelected(e())) return;
    ev.preventDefault();
    ev.stopPropagation();
    // Shift picks the range from the last clicked message; Ctrl (or a click while selecting) toggles one.
    if (ev.shiftKey && !ev.ctrlKey && !ev.metaKey) extendMessageSelection(e());
    else toggleMessageSelected(e());
  }

  function moreButton(ev: MouseEvent) {
    const box = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    openMessageMenu(e(), box.left, box.bottom + 4, props.roomId, props.generation, props.inThreadPane);
  }

  const gen = () => (props.generation === undefined ? session.generation() : props.generation);

  // What the core allows is asked when the pointer or focus first comes to the message, for the bar's buttons.
  const [actions, setActions] = createSignal<MessageActions | null>(null);
  let asked = false;
  function ask() {
    const g = gen();
    if (asked || g === null || !e().eventId) return;
    asked = true;
    core.messageActions(g, e().id).then(setActions, () => (asked = false));
  }
  const bar = () => barActions(e(), actions(), !!props.inThreadPane);
  const me: Hovered = { entry: e, roomId: () => props.roomId, generation: () => props.generation, inThreadPane: () => !!props.inThreadPane };
  function enter() {
    hovered = me;
    ask();
  }
  function leave() {
    if (hovered === me) hovered = null;
  }
  onCleanup(leave);

  // React: a popover with the favourite reactions and a "+" for the emoji picker.
  async function reactButton(ev: MouseEvent) {
    const g = gen();
    if (g === null) return;
    const box = anchorOf((ev.currentTarget as HTMLElement).getBoundingClientRect());
    let allowed: MessageActions;
    try {
      allowed = actions() ?? (await core.messageActions(g, e().id));
    } catch (x) {
      return showError(x);
    }
    if (!allowed.react) return;
    openReactPopover({
      anchor: box,
      keys: quickReactions(favourites(), allowed.allowedReactions),
      chosen: e().reactions.filter((r) => r.own).map((r) => r.key),
      allowed: allowed.allowedReactions,
      onSelect: (key) => react(e(), key, g),
    });
  }

  return (
    <div
      class="message"
      classList={{
        own: e().own,
        first: props.first,
        last: props.last,
        highlighted: e().highlighted,
        focused: props.focused,
        "kept-deleted": e().deleted,
        picked: isMessageSelected(e().id),
        picking: !props.inThreadPane && isSelectingMessages(),
        bursting: burst() !== null,
      }}
      data-event={e().eventId ?? undefined}
      onContextMenu={menu}
      onMouseEnter={enter}
      onMouseLeave={leave}
      onFocusIn={ask}
      ref={(el) => el.addEventListener("click", pick, true)}
    >
      <Show when={!props.inThreadPane && isSelectingMessages() && canBeSelected(e())}>
        <span class="message-check" classList={{ on: isMessageSelected(e().id) }} aria-hidden="true">
          <Show when={isMessageSelected(e().id)}>
            <Icon name="check" size={14} />
          </Show>
        </span>
      </Show>
      <Show when={!e().own}>
        <div class="message-avatar">
          <Show when={props.last}>
            <Avatar id={e().sender} name={e().senderName} avatar={e().senderAvatar} size={28} />
          </Show>
        </div>
      </Show>
      <div class="message-body">
        <Show when={props.first && props.showName && !e().own}>
          <div class="message-sender">{e().senderName}</div>
        </Show>
        <Show when={!quoteInside() && e().replyTo}>
          {(reply) => (
            <button class="reply-quote" onClick={() => props.onJump(reply().eventId)}>
              <span class="reply-name">{reply().own ? "You" : (reply().senderName ?? "…")}</span>
              <span class="reply-text">{reply().text ?? "Loading…"}</span>
            </button>
          )}
        </Show>
        <div class="bubble-row">
          <div
            class="bubble"
            classList={{
              [e().content.type]: true,
              media: media(),
              bare: bare(),
              failed: e().sendState === "failed",
              sending: e().sendState === "sending",
              [`burst-${burst()?.style}`]: burst() !== null,
            }}
            style={burst() ? { "--burst-length": `${burst()!.durationMs}ms` } : undefined}
            title={e().deleted ? `Deleted · ${clock(e().timestamp)}` : clock(e().timestamp)}
          >
            <Show when={quoteInside() && e().replyTo}>
              {(reply) => (
                <button class="reply-quote inside" onClick={() => props.onJump(reply().eventId)}>
                  <span class="reply-name">{reply().own ? "You" : (reply().senderName ?? "…")}</span>
                  <span class="reply-text">{reply().text ?? "Loading…"}</span>
                </button>
              )}
            </Show>
            <MessageContent entry={e()} />
            <Show when={e().edited}>
              <span class="message-meta"> (edited)</span>
            </Show>
            <Show when={appearance().showMessageTimes && !bare()}>
              <span class="message-meta message-time">{clock(e().timestamp)}</span>
            </Show>
            <Show when={e().shield}>
              {(shield) => (
                <span class="message-shield" classList={{ red: shield().red }} title={shieldText(shield().code)} aria-label={shieldText(shield().code)}>
                  <Icon name="shield" size={13} />
                </span>
              )}
            </Show>
            <Show when={e().deleted}>
              <span class="message-meta deleted-label"> Deleted</span>
            </Show>
            <TelegramPostFooter entry={e()} roomId={props.roomId} />
          </div>
          <Show when={burst()}>{(b) => <ReactionBurst burst={b()} />}</Show>
          <Show when={badgeNetwork(e(), showNetworks())}>
            {(network) => (
              <span class="message-network">
                <NetworkBadge network={network()} size={16} outline={false} />
              </span>
            )}
          </Show>
          <div class="hover-bar">
            <button class="hover-button" aria-label="React" title="React" onClick={reactButton}>
              <Icon name="smile" size={18} />
            </button>
            <Show when={bar().reply}>
              <button class="hover-button" aria-label="Reply" title={keyTitle("Reply", "reply")} onClick={() => setComposerMode({ kind: "reply", entry: e() })}>
                <Icon name="reply" size={18} />
              </button>
            </Show>
            <Show when={bar().edit}>
              <button class="hover-button" aria-label="Edit" title={keyTitle("Edit", "edit")} onClick={() => setComposerMode({ kind: "edit", entry: e() })}>
                <Icon name="edit" size={18} />
              </button>
            </Show>
            <Show when={bar().forward}>
              <button class="hover-button" aria-label="Forward" title={keyTitle("Forward", "forward")} onClick={() => gen() !== null && run("forward", e(), gen()!, props.roomId)}>
                <Icon name="send" size={18} />
              </button>
            </Show>
            <Show when={bar().thread}>
              <button class="hover-button" aria-label="Reply in thread" title={keyTitle("Reply in thread", "thread")} onClick={() => run("thread", e(), gen() ?? 0, props.roomId)}>
                <Icon name="thread" size={18} />
              </button>
            </Show>
            <button class="hover-button" aria-label="More" title="More" onClick={moreButton}>
              <Icon name="more" size={18} />
            </button>
          </div>
        </div>
        <TelegramButtons entry={e()} roomId={props.roomId} />
        <Show when={e().reactions.length > 0}>
          <div class="reactions">
            <For each={e().reactions}>
              {(r) => (
                <button class="reaction" classList={{ own: r.own }} title={r.senders.join(", ")} onClick={() => react(e(), r.key, props.generation)}>
                  <span class="reaction-key">{r.key}</span>
                  <Show when={r.count > 1}>
                    <span class="reaction-count">{r.count}</span>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={e().threadReplies > 0}>
          <Show
            when={!props.inThreadPane && e().eventId}
            fallback={
              <div class="thread-note">
                <Icon name="thread" size={14} /> {e().threadReplies} {e().threadReplies === 1 ? "reply" : "replies"} in thread
              </div>
            }
          >
            {(root) => (
              <button class="thread-note thread-open" onClick={() => openThreadPane(root(), threadRoom(e(), props.roomId))}>
                <Icon name="thread" size={14} /> {e().threadReplies} {e().threadReplies === 1 ? "reply" : "replies"} in thread
              </button>
            )}
          </Show>
        </Show>
        <Show when={e().inThread && !props.inThreadPane}>
          <div class="thread-note">In a thread</div>
        </Show>
        <Show when={e().sendState === "failed"}>
          <div class="message-failed">
            Not sent ·{" "}
            <button class="link-button" onClick={() => {
                const gen = props.generation === undefined ? session.generation() : props.generation;
                if (gen !== null) attempt(core.retrySend(gen, e().id));
              }}>
              Send again
            </button>
          </div>
        </Show>
        <Show when={showsNotDelivered(e())}>
          <div class="delivery not-delivered" title="The network refused it. See the bridge's message in the chat.">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true">
              <path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm1 15h-2v-2h2v2zm0-4h-2V7h2v6z" />
            </svg>
            Not delivered
          </div>
        </Show>
        <Show when={props.lastOwn && showsDelivered(e())}>
          <div class="delivery" title="Delivered" aria-label="Delivered">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true">
              <path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm-2 15-5-5 1.41-1.41L10 14.17l7.59-7.59L19 8l-9 9z" />
            </svg>
          </div>
        </Show>
        <Show when={e().readBy.length > 0}>
          <div class="read-by" title={`Seen by ${e().readBy.map((p) => p.name).join(", ")}`}>
            <For each={e().readBy.slice(0, 5)}>{(p) => <Avatar id={p.userId} name={p.name} avatar={p.avatar} size={16} />}</For>
            <Show when={e().readBy.length > 5}>
              <span class="read-more">+{e().readBy.length - 5}</span>
            </Show>
          </div>
        </Show>
      </div>
    </div>
  );
}

/** The text an edit starts from. */
export function editStart(entry: EventEntry): string {
  return editableText(entry.content);
}

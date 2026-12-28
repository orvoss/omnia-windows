import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { createVirtualizer } from "@tanstack/solid-virtual";
import { core, errorText, type ChatRow, type EventEntry, type TimelineEntry } from "../lib/core";
import { openChatMenu } from "../lib/headerMenu";
import { NetworkTabs } from "./NetworkTabs";
import { registerJumper } from "../lib/jump";
import { chatNetworks } from "../lib/merged";
import { NETWORKS } from "../lib/networks";
import { pane, showPane, closePane } from "../lib/panes";
import { clearPins, refreshPins } from "../lib/pinned";
import { timelineRows } from "../lib/albums";
import { backToLive, openRoomAt, retryOpenRoom, session, setPendingFocus } from "../lib/session";
import { openTopMessages } from "../lib/topMessages";
import { dividerLabel } from "../lib/format";
import { positions, showsSenderName } from "../lib/groups";
import {
  TIMELINE_OVERSCAN,
  TIMELINE_PADDING_Y,
  estimatePrependedHeight,
  estimateTimelineRowHeight,
  findEventRowIndex,
  isNearBottom,
  prependedRowCount,
  scrollDistances,
} from "../lib/timelineVirtual";
import { typingText } from "../lib/messages";
import { showError } from "../lib/overlays";
import { createStableKeyFn, timelineRowKeys } from "../lib/stableKeys";
import { Avatar } from "./Avatar";
import { ChatThemeDialog } from "./ChatThemeDialog";
import { Composer } from "./Composer";
import { Icon } from "./Icon";
import { PinnedBanner } from "./PinnedBanner";
import { MediaViewer } from "./MediaViewer";
import { NetworkBadge } from "./NetworkBadge";
import { TopMessages } from "./TopMessages";
import { Message, registerMessageKeys } from "./Message";
import { ReactPopover } from "./ReactPopover";
import { HEADER_PANELS, isPanelOpen, panelTitle } from "../lib/headerPanels";
import { openChatSearch } from "../lib/chatInfo";
import { MessageSelectionBar } from "./MessageSelectionBar";
import { isSelectingMessages, setMessageOrder, stopSelectingMessages } from "../lib/messageSelection";
import { TranslateBar } from "./TranslateBar";
import { chatTimelineChanged, openChatTranslation, translationInfo } from "../lib/translation";
import { openChatTheme, openChatTokens } from "../lib/chatTheme";
import { thumbnailUrl } from "../lib/media";
import { linkedChat, openLinkedChat, refreshLinkedChat, unreadBadge } from "../lib/linkedChat";
import { isMac } from "../lib/platform";
import "./Timeline.css";

/** Older messages load when the top is this close (px). */
const LOAD_MORE_AT = 600;
/** How long a failed load of older messages waits before the next try. */
const PAGINATE_RETRY_MS = 5000;
/** How long a message jumped to stays marked. */
const FOCUS_MS = 1600;

export function Timeline(props: { room: ChatRow | null; onBack: () => void }) {
  let scroller!: HTMLDivElement;
  const [error, setError] = createSignal<string | null>(null);
  const [focused, setFocused] = createSignal<string | null>(null);

  // The timeline as drawn: Telegram's reaction counts merged in, photos and videos sent together as albums.
  const rows = createMemo(() => timelineRows(session.timeline, session.telegramExtras));
  // Precomputed group boundaries (`first`, `last`) in one O(n) pass over `rows()`.
  const rowPositions = createMemo(() => positions(rows()));
  // The same function (not a new closure per update) while the ids are unchanged: a reaction or typing notice would
  // otherwise make the virtualizer rebuild every row's offset.
  const keyOf = createStableKeyFn(() => timelineRowKeys(rows()));
  const virtualizer = createVirtualizer({
    get count() {
      return rows().length;
    },
    getScrollElement: () => scroller,
    estimateSize: (i) => estimateTimelineRowHeight(rows()[i], rowPositions()[i]),
    overscan: TIMELINE_OVERSCAN,
    paddingStart: TIMELINE_PADDING_Y,
    paddingEnd: TIMELINE_PADDING_Y,
    get getItemKey() {
      return keyOf();
    },
  });

  // Auto-follow the bottom on room open and while near the bottom; anchor scrollTop when older history prepends.
  let stickToBottom = true;
  let adjustingScroll = false;
  let adjustRaf: number | undefined;
  let prevRowIds: string[] = [];

  function withProgrammaticScroll(apply: () => void) {
    adjustingScroll = true;
    apply();
    if (adjustRaf !== undefined) cancelAnimationFrame(adjustRaf);
    adjustRaf = requestAnimationFrame(() => {
      adjustRaf = undefined;
      adjustingScroll = false;
    });
  }
  onCleanup(() => {
    if (adjustRaf !== undefined) cancelAnimationFrame(adjustRaf);
  });

  function scrollToBottom() {
    if (!scroller) return;
    withProgrammaticScroll(() => {
      scroller.scrollTop = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
    });
  }

  createEffect(
    on([session.openRoomId, session.generation], () => {
      prevRowIds = [];
      stickToBottom = !session.focused() && !session.pendingFocus();
      if (stickToBottom) queueMicrotask(scrollToBottom);
    }),
  );

  createEffect(
    on(rows, (nextRows) => {
      const nextIds = nextRows.map((r) => r.id);
      const prepended = prependedRowCount(prevRowIds, nextIds);
      prevRowIds = nextIds;
      if (!scroller) return;
      if (prepended > 0 && !stickToBottom) {
        const delta = estimatePrependedHeight(nextRows, rowPositions(), prepended);
        withProgrammaticScroll(() => {
          scroller.scrollTop += delta;
        });
      } else if (stickToBottom && !session.focused() && !session.pendingFocus()) {
        queueMicrotask(scrollToBottom);
      }
    }),
  );

  // Dynamic height updates (images loading, translations expanding, reactions added) keep pinned chats at the bottom.
  createEffect(
    on(
      () => virtualizer.getTotalSize(),
      () => {
        if (stickToBottom && !session.focused() && !session.pendingFocus()) {
          scrollToBottom();
        }
      },
    ),
  );

  // The chat's own height changes too: the pinned and translation bars appear above it after it opens, the message box
  // grows as it's typed in. A chat at its bottom stays there.
  onMount(() => {
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (stickToBottom && !session.focused() && !session.pendingFocus()) scrollToBottom();
    });
    observer.observe(scroller);
    onCleanup(() => observer.disconnect());
  });

  function onScroll() {
    if (!adjustingScroll && scroller) {
      stickToBottom = isNearBottom(scroller.scrollTop, scroller.scrollHeight, scroller.clientHeight);
    }
    maybePaginate();
  }

  // Standard top-down scroll: scrollTop === 0 is the oldest loaded message; back pagination runs while near the top.
  function maybePaginate() {
    const gen = session.generation();
    if (gen === null || !scroller) return;
    maybePaginateForward(gen);
    if (session.paginating() || session.atStart()) return;
    // After a failure, wait before asking again: each answer re-ran this at once, and a chat the server refuses
    // (one the user is no longer in) was asked for its older messages tens of times a second.
    if (failedGen === gen && Date.now() - failedAt < PAGINATE_RETRY_MS) {
      clearTimeout(retryTimer);
      retryTimer = window.setTimeout(maybePaginate, PAGINATE_RETRY_MS - (Date.now() - failedAt));
      return;
    }
    const { fromTop } = scrollDistances(scroller.scrollTop, scroller.scrollHeight, scroller.clientHeight);
    if (fromTop < LOAD_MORE_AT) {
      core.paginateBack(gen).catch((e) => {
        failedGen = gen;
        failedAt = Date.now();
        setError(errorText(e));
      });
    }
  }
  let failedGen: number | null = null;
  let failedAt = 0;
  let retryTimer: number | undefined;
  onCleanup(() => clearTimeout(retryTimer));

  // A chat opened at a message pages newer messages in going down; at the newest it becomes the live chat again.
  let forwarding = false;
  function maybePaginateForward(gen: number) {
    if (!session.focused() || forwarding || session.pendingFocus() || !scroller) return;
    const { fromBottom } = scrollDistances(scroller.scrollTop, scroller.scrollHeight, scroller.clientHeight);
    if (fromBottom > LOAD_MORE_AT) return;
    forwarding = true;
    core
      .paginateForward(gen)
      .then((atNewest) => {
        if (atNewest && session.generation() === gen) return backToLive();
      })
      .catch((e) => setError(errorText(e)))
      .finally(() => (forwarding = false));
  }

  // A newly opened chat, or a short page, keeps loading until the scroller can scroll.
  createEffect(on([session.generation, session.paginating, () => session.timeline.length], () => queueMicrotask(maybePaginate)));

  // Mark the chat read while it's shown and focused.
  let readTimer: number | undefined;
  createEffect(
    on([session.generation, () => session.timeline.length], ([gen]) => {
      window.clearTimeout(readTimer);
      if (gen === null) return;
      readTimer = window.setTimeout(() => {
        // A chat opened at an older message isn't read up to its newest yet.
        if (document.hasFocus() && !session.focused()) core.markRead(gen).catch(() => {});
      }, 500);
    }),
  );
  onCleanup(() => window.clearTimeout(readTimer));

  createEffect(on([session.openRoomId, session.generation], () => setError(null)));

  function retryLoad() {
    if (session.openError()) {
      retryOpenRoom().catch(() => {});
      return;
    }
    setError(null);
    failedGen = null;
    failedAt = 0;
    clearTimeout(retryTimer);
    maybePaginate();
  }

  // Jumping to a message (a reply's original, a pinned or top message, a permalink): scrolls to it and flashes it.
  // One that isn't loaded opens the chat at it (a focused timeline), then scrolls once it's there.
  let focusTimer: number | undefined;
  let jumpRaf: number | undefined;
  function scrollAndFlash(index: number, eventId: string) {
    stickToBottom = false;
    withProgrammaticScroll(() => {
      virtualizer.scrollToIndex(index, { align: "center" });
    });
    setFocused(eventId);
    window.clearTimeout(focusTimer);
    focusTimer = window.setTimeout(() => setFocused(null), FOCUS_MS);
    // Re-center once dynamic measurement settles around the jumped row.
    if (jumpRaf !== undefined) cancelAnimationFrame(jumpRaf);
    jumpRaf = requestAnimationFrame(() => {
      jumpRaf = undefined;
      if (focused() === eventId) {
        withProgrammaticScroll(() => {
          virtualizer.scrollToIndex(index, { align: "center" });
        });
      }
    });
  }
  function jump(eventId: string) {
    const index = findEventRowIndex(rows(), eventId);
    if (index >= 0) return scrollAndFlash(index, eventId);
    const room = session.openRoomId();
    if (room) openRoomAt(room, eventId).catch(showError);
  }
  createEffect(
    on([session.pendingFocus, rows], ([eventId, currentRows]) => {
      if (!eventId) return;
      const index = findEventRowIndex(currentRows, eventId);
      if (index < 0) return;
      setPendingFocus(null);
      queueMicrotask(() => scrollAndFlash(index, eventId));
    }),
  );
  onCleanup(() => {
    window.clearTimeout(focusTimer);
    if (jumpRaf !== undefined) cancelAnimationFrame(jumpRaf);
  });
  onCleanup(registerJumper(jump));

  // The pinned banner follows the open chat's pins: asked when it opens and, a moment after the timeline changes
  // (a pin shows up as a state change), again; the core only fetches pins it hasn't got.
  let pinTimer: number | undefined;
  createEffect(
    on(session.openRoomId, (id) => {
      clearPins();
      if (id) refreshPins(id);
    }),
  );
  createEffect(
    on(
      () => session.timeline.length,
      () => {
        window.clearTimeout(pinTimer);
        const id = session.openRoomId();
        if (id) pinTimer = window.setTimeout(() => refreshPins(id), 1500);
      },
      { defer: true },
    ),
  );
  onCleanup(() => window.clearTimeout(pinTimer));

  // Translation follows the open chat: what it covers is worked out from its timeline (and its Telegram buttons).
  createEffect(
    on(session.openRoomId, (room) =>
      openChatTranslation(
        room,
        () => session.timeline,
        () => Object.values(session.telegramExtras).flatMap((x) => (x.buttons ?? []).flat().map((b) => b.text)),
      ),
    ),
  );
  createEffect(
    on([() => session.timeline.length, () => Object.keys(session.telegramExtras).length, translationInfo, () => session.openRoomId()], () => chatTimelineChanged()),
  );

  // The selection belongs to the chat it was made in.
  createEffect(on(session.openRoomId, stopSelectingMessages, { defer: true }));
  onCleanup(stopSelectingMessages);

  // Shift+click picks a range in this order; R, E, F, T, C and Delete act on the message under the pointer.
  setMessageOrder(rows);
  onCleanup(registerMessageKeys());
  // The newest of the user's messages: the one that shows the "delivered" check.
  const lastOwnId = createMemo(() => {
    const all = rows();
    for (let n = all.length - 1; n >= 0; n--) {
      const r = all[n];
      if (r.kind === "event" && r.own && r.content.type !== "info") return r.id;
    }
    return null;
  });

  const photoUrl = () => thumbnailUrl(openChatTheme()?.wallpaper, 1600, 1);

  return (
    <div class="timeline" classList={{ themed: !!openChatTheme() }} style={openChatTokens()}>
      <Show when={isSelectingMessages()}>
        <MessageSelectionBar rows={rows} />
      </Show>
      <header class="chat-header" hidden={isSelectingMessages()} data-tauri-drag-region={isMac() ? "" : undefined}>
        <button class="icon-button back" aria-label="Back" onClick={props.onBack}>
          ←
        </button>
        <Show when={props.room}>
          {(room) => (
            <>
              <button
                class="chat-title-button"
                title="Chat details"
                onClick={() => (pane()?.kind === "details" ? closePane() : showPane({ kind: "details" }))}
              >
                <Avatar id={room().id} name={room().name} avatar={room().avatar} size={36} network={chatNetworks(room()).length === 1 ? chatNetworks(room())[0] : null} />
                <span class="chat-title-stack">
                  <span class="chat-title">{room().name}</span>
                  <Show when={chatNetworks(room()).length > 0}>
                    <span class="chat-networks">
                      <Show when={chatNetworks(room()).length > 1}>
                        <For each={chatNetworks(room())}>{(network) => <NetworkBadge network={network} size={12} outline={false} />}</For>
                      </Show>
                      <span class="chat-networks-names">{chatNetworks(room()).map((n) => NETWORKS[n].name).join(" · ")}</span>
                    </span>
                  </Show>
                  <Show when={linkedChat() && !linkedChat()!.isGroup && linkedChat()}>
                    {(channel) => (
                      <span
                        class="chat-linked-channel"
                        role="link"
                        tabIndex={0}
                        title="Open the channel"
                        onClick={(e) => {
                          e.stopPropagation();
                          openLinkedChat(channel());
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.stopPropagation();
                            openLinkedChat(channel());
                          }
                        }}
                      >
                        {channel().title || "Channel"} ›
                      </span>
                    )}
                  </Show>
                </span>
              </button>
              <For each={HEADER_PANELS}>
                {(panel) => (
                  <button
                    class="icon-button header-panel"
                    classList={{ pressed: isPanelOpen(panel, pane()), "wide-only": !!panel.wideOnly }}
                    aria-label={panel.label}
                    aria-pressed={isPanelOpen(panel, pane())}
                    title={panelTitle(panel)}
                    onClick={() => {
                      if (isPanelOpen(panel, pane())) return closePane();
                      if (panel.kind === "search") openChatSearch({ roomId: room().roomId, mergedRoomIds: room().mergedRoomIds ?? [] });
                      else showPane({ kind: panel.kind });
                    }}
                  >
                    <Icon name={panel.icon} size={20} />
                  </button>
                )}
              </For>
              <button class="icon-button wide-only" aria-label="Top messages" title="Top messages" onClick={openTopMessages}>
                <Icon name="star" size={20} />
              </button>
              <button
                class="icon-button"
                aria-label="Chat menu"
                title="Chat menu"
                onClick={(e) => openChatMenu(room(), e.currentTarget.getBoundingClientRect())}
              >
                <Icon name="more" size={20} />
              </button>
            </>
          )}
        </Show>
      </header>
      <Show when={props.room}>{(room) => <NetworkTabs room={room()} />}</Show>
      <PinnedBanner />
      <TranslateBar />
      <div
        class="timeline-scroller"
        classList={{ "has-photo": !!openChatTheme()?.wallpaper }}
        style={{ "--chat-photo-url": photoUrl() ? `url("${photoUrl()}")` : undefined }}
        ref={scroller}
        onScroll={onScroll}
      >
        <div class="timeline-items selectable">
          <Show when={session.opening() || session.paginating()}>
            <div class="timeline-note">Loading…</div>
          </Show>
          <div class="timeline-virtual" style={{ height: `${virtualizer.getTotalSize()}px` }}>
            <For each={virtualizer.getVirtualItems()}>
              {(virtual) => (
                // Key the row DOM and `<Message>` instance by `virtual.key`: solid-virtual reconciles `virtualItems`
                // by `index`, so prepends/room switches reuse the same slot for a different row. Keying prevents stale
                // `elementsCache` / `ResizeObserver` collisions and avoids carrying message state across rows.
                <Show when={String(virtual.key)} keyed>
                  {(_key) => {
                    const entry = () => rows()[virtual.index];
                    const pos = () => rowPositions()[virtual.index] ?? { first: true, last: true };
                    let rowEl: HTMLDivElement | undefined;
                    // Setting `dataset.index` inside `ref` is required because Solid runs `ref` before JSX attribute
                    // effects, so `measureElement` would otherwise see a missing `data-index` and skip observing.
                    createEffect(() => {
                      const idx = virtual.index;
                      if (!rowEl) return;
                      rowEl.dataset.index = String(idx);
                      queueMicrotask(() => {
                        if (rowEl?.isConnected) virtualizer.measureElement(rowEl);
                      });
                    });
                    onCleanup(() => {
                      queueMicrotask(() => virtualizer.measureElement(null));
                    });
                    return (
                      <div
                        class="timeline-row"
                        data-index={virtual.index}
                        ref={(el) => {
                          rowEl = el;
                          el.dataset.index = String(virtual.index);
                          virtualizer.measureElement(el);
                        }}
                        style={{ transform: `translateY(${virtual.start}px)` }}
                      >
                        <Show when={entry()}>
                          {(item) => (
                            <Switch>
                              <Match when={item().kind === "dayDivider" && item()}>
                                {(d) => {
                                  const divider = () => d() as Extract<TimelineEntry, { kind: "dayDivider" }>;
                                  return <div class="day-divider" classList={{ "time-gap": !!divider().timeGap }}>{dividerLabel(divider())}</div>;
                                }}
                              </Match>
                              <Match when={item().kind === "timelineStart"}>
                                <div class="timeline-note">Start of the chat</div>
                              </Match>
                              <Match when={item().kind === "readMarker"}>
                                <div class="read-marker">New</div>
                              </Match>
                              <Match when={item().kind === "event" && (item() as EventEntry).content.type === "info" && item()}>
                                {(e) => <div class="info-line">{(e() as EventEntry).summary}</div>}
                              </Match>
                              <Match when={item().kind === "event" && item()}>
                                {(e) => (
                                  <Message
                                    entry={e() as EventEntry}
                                    first={pos().first}
                                    last={pos().last}
                                    showName={showsSenderName(props.room, (e() as EventEntry).senderName)}
                                    roomId={session.openRoomId()}
                                    focused={focused() !== null && focused() === (e() as EventEntry).eventId}
                                    onJump={jump}
                                    lastOwn={(e() as EventEntry).id === lastOwnId()}
                                  />
                                )}
                              </Match>
                            </Switch>
                          )}
                        </Show>
                      </div>
                    );
                  }}
                </Show>
              )}
            </For>
          </div>
        </div>
      </div>
      <Show when={session.focused()}>
        <button class="to-newest" onClick={() => backToLive().catch(showError)}>
          <Icon name="lowPriority" size={16} /> Newest messages
        </button>
      </Show>
      <div class="typing-line" aria-live="polite">
        <Show when={session.typing().length > 0}>
          <span class="typing-dots" aria-hidden="true">
            <span />
            <span />
            <span />
          </span>
          {typingText(session.typing())}
        </Show>
      </div>
      <Show when={session.openError() ?? error()}>
        {(message) => (
          <div class="timeline-error error">
            <span>{message()}</span>
            <button type="button" class="timeline-retry" onClick={retryLoad}>
              Retry
            </button>
          </div>
        )}
      </Show>
      <DiscussButton />
      <Composer />
      <MediaViewer />
      <TopMessages />
      <ChatThemeDialog />
      <ReactPopover />
    </div>
  );
}

/**
 * A Telegram channel's floating button that opens its discussion group, with the group's unread count. The count is
 * asked for again every minute while the channel is open.
 */
function DiscussButton() {
  const timer = setInterval(refreshLinkedChat, 60_000);
  onCleanup(() => clearInterval(timer));
  return (
    <Show when={linkedChat()?.isGroup && linkedChat()}>
      {(group) => (
        <button class="discuss-button" aria-label="Discuss" title={group().title ? `Discuss in ${group().title}` : "Discuss"} onClick={() => openLinkedChat(group())}>
          <Icon name="thread" size={22} />
          <Show when={group().unread > 0}>
            <span class="discuss-unread">{unreadBadge(group().unread)}</span>
          </Show>
        </button>
      )}
    </Show>
  );
}

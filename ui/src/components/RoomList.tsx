import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { createVirtualizer } from "@tanstack/solid-virtual";
import { listen } from "@tauri-apps/api/event";
import { core, type ChatRow } from "../lib/core";
import { listItems, neighbourChat } from "../lib/chatList";
import { previewTypingText, roomsToWatch, typingIn } from "../lib/listTyping";
import { canAct, hasUnread, openChatMenu, openSnoozeMenu, toggleArchive, toggleMuted, togglePinned, toggleRead } from "../lib/chatMenu";
import { SHORTCUT_HINTS, chatBracketKey, chatShortcut, isChatStepKey, isTyping, menuChatShortcut, menuChatStep, moveFocus, type ChatShortcut } from "../lib/chatShortcuts";
import { canSelect, extendSelection, isSelected, isSelecting, selection as pickedIds, toggleSelected } from "../lib/chatSelection";
import { search } from "../lib/search";
import { IDLE_MS, cooldownMs, canSwipe, offsetAfterWheel, swipeAction, swipeAt, swipeLabel, type Swipe } from "../lib/swipe";
import { badgeText, listTime, reminderTime } from "../lib/format";
import { emptyListText } from "../lib/emptyList";
import { attempt, overlayOpen, showError, showToast } from "../lib/overlays";
import { chatLabel, contactOpen, followContact, openContact, peopleItems, peopleQuery, shownPeople } from "../lib/people";
import { openRoom, session } from "../lib/session";
import { flattenFolders, isFolderOpen, listedChats, openFolderIds, setFolderOpen, toggleFolder, treeKey, type ListRow } from "../lib/folderOpen";
import { dragItems } from "../lib/chatDrop";
import { dragging as dragged, dropHover, pressRow } from "../lib/chatDrag";
import { createStableKeyFn, roomListKeys } from "../lib/stableKeys";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import { rowAvatar, rowHeight } from "../lib/listDensity";
import "./RoomList.css";

/** The People view is the list sorted A to Z and narrowed by the filter box; every other view is as the core arranged it,
 * with the chats of the folders that are open under their folder row. */
const inPeople = () => session.selection().view === "people";
function listedRows(): ListRow[] {
  return inPeople()
    ? shownPeople(session.rooms, peopleQuery()).map((row) => ({ row, parent: null }))
    : flattenFolders(session.rooms, openFolderIds(), session.pinned);
}

const HEADER = 32;
/** The rooms on screen are sent to the core when they have stayed the same this long. */
const WATCH_DELAY_MS = 250;

// The list takes the keyboard focus itself (its rows aren't tab stops: the virtual list unmounts rows that scroll
// away), and Up and Down move a ring between the rows. `focusedId` is the ring's row (`ChatRow.id`).
const [focusedId, setFocusedId] = createSignal<string | null>(null);
/** The list has the keyboard focus. */
const [listFocused, setListFocused] = createSignal(false);
/** The ring shows: after a key, not after a click. */
const [ring, setRing] = createSignal(false);
/** The focus is coming from the pointer, not the Tab key. */
let pointerFocus = false;

/** What a click or Enter on a row does (a folder opens or closes in place, a person opens their card, a chat opens). */
function openListRow(room: ChatRow) {
  // In People a person's row opens their newest chat and their contact card beside it.
  if (room.person && inPeople()) {
    openContact(room.roomId);
    openRoom(room.roomId).catch((e) => console.warn(e));
  } else if (room.folder) toggleFolder(room.folder.id);
  else openRoom(room.roomId).catch((e) => console.warn(e));
}

export function RoomList() {
  let scroller!: HTMLDivElement;
  // The rows with their section headers; the virtual list draws these.
  const entries = createMemo(listedRows);
  const shown = createMemo(() => entries().map((e) => e.row));
  /** The folder each chat under an open folder is shown in, by row id. */
  const parents = createMemo(() => new Map(entries().flatMap((e) => (e.parent ? [[e.row.id, e.parent] as const] : []))));
  // A low priority chat in a folder doesn't start the "Low priority" section: only the list's own rows do.
  const items = createMemo(() =>
    inPeople() ? peopleItems(shown()) : listItems(entries().map((e) => ({ lowPriority: e.parent === null && e.row.lowPriority }))),
  );
  // The virtualizer measures again only when its key function (or the count) changes, and a header moving to another
  // place changes the sizes without changing the count. So the function is replaced when the keys differ, and only then:
  // a new message in a chat keeps every key, so the offsets aren't rebuilt.
  const keyOf = createStableKeyFn(() => roomListKeys(items(), shown()));
  const virtualizer = createVirtualizer({
    get count() {
      return items().length;
    },
    getScrollElement: () => scroller,
    estimateSize: (i) => (items()[i]?.kind === "header" ? HEADER : rowHeight()),
    overscan: 8,
    get getItemKey() {
      return keyOf();
    },
  });

  // Changing the row height measures the list again.
  createEffect(on(rowHeight, () => virtualizer.measure(), { defer: true }));

  // The core watches who is typing in the rows on screen (and the pinned chats), for "typing…" in place of a preview. Scrolling
  // changes the rows fast, so the rooms are sent when they've been the same for a moment.
  let watchTimer: ReturnType<typeof setTimeout> | undefined;
  let watched = "";
  createEffect(() => {
    const visible = virtualizer.getVirtualItems().flatMap((v) => {
      const entry = items()[v.index];
      const room = entry?.kind === "row" ? shown()[entry.index] : undefined;
      return room ? [room] : [];
    });
    const rooms = roomsToWatch(visible, session.pinned);
    clearTimeout(watchTimer);
    if (rooms.join(",") === watched) return;
    watchTimer = setTimeout(() => {
      watched = rooms.join(",");
      core.watchTyping(rooms).catch((e) => console.warn(e));
    }, WATCH_DELAY_MS);
  });
  onCleanup(() => {
    clearTimeout(watchTimer);
    core.watchTyping([]).catch(() => {});
  });

  // A different view starts at the top.
  createEffect(on([session.selection, peopleQuery], () => scroller && (scroller.scrollTop = 0), { defer: true }));

  /** Scrolls the row (by index into `shown()`) into view, through the virtual list. */
  function reveal(inList: number) {
    const at = items().findIndex((i) => i.kind === "row" && i.index === inList);
    if (at >= 0) virtualizer.scrollToIndex(at);
  }

  // Alt+Up / Alt+Down (and Ctrl/Cmd+[ / ], the Go menu's Previous and Next Chat) move to the previous / next chat,
  // pinned circles first, then the list (folders skipped).
  function stepChat(step: -1 | 1) {
    const chats = [...session.pinned, ...shown()].filter((r) => !r.folder);
    const next = neighbourChat(chats, session.openRoomId(), step);
    if (!next) return;
    openRoom(next.roomId).catch((err) => console.warn(err));
    setFocusedId(next.id);
    reveal(shown().findIndex((r) => r.id === next.id));
  }
  function onAltArrow(e: KeyboardEvent) {
    e.preventDefault();
    stepChat(e.key === "ArrowDown" ? 1 : -1);
  }
  /** Whether something is on top of the list (a menu, a dialog, search, the viewer…), which has the keys then. */
  const covered = () => overlayOpen({ viewer: !!session.viewing(), search: search.open() });

  /** The chat the shortcuts act on: the focused row when the list has focus, else the open chat. */
  function shortcutTarget(): ChatRow | undefined {
    const focused = listFocused() ? shown().find((r) => r.id === focusedId()) : undefined;
    if (focused && !(focused.person && inPeople())) return focused;
    const open = session.openRoomId();
    return open ? listedChats(session.pinned, session.rooms).find((r) => r.roomId === open) : undefined;
  }
  /** Where a menu for the target opens: at its row, if that is on screen. */
  function menuPlace(row: ChatRow): { x: number; y: number } {
    const el = [...scroller.querySelectorAll<HTMLElement>("[data-row-id]")].find((n) => n.dataset.rowId === row.id);
    const box = (el ?? scroller).getBoundingClientRect();
    return el ? { x: box.left + 72, y: box.bottom } : { x: box.left + 16, y: box.top + 16 };
  }

  /** Runs a chat shortcut on its target; whether there was one to run it on. */
  function runShortcut(shortcut: ChatShortcut): boolean {
    const row = shortcutTarget();
    if (!row || !canAct(row)) return false;
    if (shortcut === "archive") toggleArchive(row);
    else if (shortcut === "toggleRead") toggleRead(row);
    else if (shortcut === "pin") togglePinned(row);
    else if (shortcut === "mute") toggleMuted(row);
    else openSnoozeMenu(row, menuPlace(row));
    return true;
  }

  // The shortcuts work anywhere but while typing (and not under a menu, a dialog or search).
  function onShortcut(e: KeyboardEvent) {
    const shortcut = chatShortcut(e);
    if (!shortcut || isTyping(e.target) || isSelecting() || covered()) return;
    if (runShortcut(shortcut)) e.preventDefault();
  }

  function onWindowKeyDown(e: KeyboardEvent) {
    const bracket = chatBracketKey(e);
    // On macOS ⌥↑/⌥↓ in a text field move the caret to the paragraph's start or end, so they're left alone there.
    if (isChatStepKey(e)) onAltArrow(e);
    else if (bracket !== null) {
      if (covered()) return;
      e.preventDefault();
      stepChat(bracket);
    } else onShortcut(e);
  }
  onMount(() => window.addEventListener("keydown", onWindowKeyDown));
  onCleanup(() => window.removeEventListener("keydown", onWindowKeyDown));

  // macOS's Go menu: its key equivalents take the keys before the page sees them, so its items come here as actions.
  onMount(() => {
    if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return;
    const unlisten = listen<string>("menu-action", (e) => {
      if (covered()) return;
      const step = menuChatStep(e.payload);
      if (step !== null) return stepChat(step);
      const shortcut = menuChatShortcut(e.payload);
      if (shortcut && !isTyping(document.activeElement) && !isSelecting()) runShortcut(shortcut);
    });
    onCleanup(() => unlisten.then((stop) => stop()));
  });

  // With the focus on the list: Up and Down move the ring, Enter opens the row.
  function onListKeyDown(e: KeyboardEvent) {
    if (e.target !== e.currentTarget || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const ids = shown().map((r) => r.id);
      const open = shown().find((r) => r.roomId === session.openRoomId())?.id ?? null;
      const current = ids.includes(focusedId() ?? "") ? focusedId() : open;
      const next = moveFocus(ids, current, e.key === "ArrowDown" ? 1 : -1);
      if (next === null) return;
      setFocusedId(next);
      setRing(true);
      reveal(ids.indexOf(next));
    } else if (e.key === "Enter" || e.key === "ArrowRight" || e.key === "ArrowLeft") {
      const row = shown().find((r) => r.id === focusedId());
      if (!row) return;
      // A folder: Enter opens or closes it, Right opens it (or goes to its first chat), Left closes it (or goes from a chat to its folder).
      const parent = parents().get(row.id) ?? null;
      const open = row.folder ? isFolderOpen(row.folder.id) : false;
      const action = inPeople() ? null : treeKey(e.key, { isFolder: !!row.folder, open, parent });
      if (action) {
        e.preventDefault();
        const folderId = row.folder?.id;
        if (action === "toggle" && folderId) toggleFolder(folderId);
        else if (action === "open" && folderId) setFolderOpen(folderId, true);
        else if (action === "close" && folderId) setFolderOpen(folderId, false);
        else if (action === "firstChild" && folderId) focusRow(shown().find((r) => parents().get(r.id) === folderId)?.id);
        else if (action === "parent") focusRow(shown().find((r) => r.folder?.id === parent)?.id);
        return;
      }
      if (e.key !== "Enter") return;
      e.preventDefault();
      if (isSelecting()) toggleSelected(row);
      else openListRow(row);
    }
  }
  function focusRow(id: string | undefined) {
    if (id === undefined) return;
    setFocusedId(id);
    setRing(true);
    reveal(shown().findIndex((r) => r.id === id));
  }
  // Tabbing in puts the ring on the open chat's row (or the first); a click doesn't show one.
  function onListFocus() {
    setListFocused(true);
    if (pointerFocus) return;
    if (!shown().some((r) => r.id === focusedId())) setFocusedId(shown().find((r) => r.roomId === session.openRoomId())?.id ?? shown()[0]?.id ?? null);
    setRing(true);
  }

  return (
    <div
      class="room-list"
      classList={{ "drop-over": dropHover()?.kind === "list" }}
      ref={scroller}
      tabindex="0"
      aria-label="Chats"
      onKeyDown={onListKeyDown}
      onFocus={onListFocus}
      onBlur={() => setListFocused(false)}
    >
      <Show when={session.roomsLoaded() || session.rooms.length > 0} fallback={<div class="room-list-empty">Loading chats…</div>}>
        <Show when={shown().length > 0} fallback={<EmptyList />}>
          <div style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
            <For each={virtualizer.getVirtualItems()}>
              {(virtual) => {
                const entry = () => items()[virtual.index];
                const header = () => {
                  const e = entry();
                  return e?.kind === "header" ? e : undefined;
                };
                const row = () => {
                  const e = entry();
                  return e?.kind === "row" ? shown()[e.index] : undefined;
                };
                return (
                  <>
                    <Show when={header()}>{(h) => <SectionHeader label={h().label} top={virtual.start} />}</Show>
                    <Show when={row()}>
                      {(room) => <RoomRow room={room()} top={virtual.start} parent={parents().get(room().id) ?? null} getEntries={entries} />}
                    </Show>
                  </>
                );
              }}
            </For>
          </div>
        </Show>
      </Show>
    </div>
  );
}

/** An empty list says how chats get there (not when a network or a filter chip is on: then it's just the filter). */
function EmptyList() {
  const text = () => {
    if (session.rooms.length > 0) return null;
    const { view, network, filters } = session.selection();
    return network || filters.length > 0 ? null : emptyListText(view, false);
  };
  return (
    <div class="room-list-empty">
      <Show when={text()} fallback={session.rooms.length > 0 ? "Nobody matches." : "Nothing here."}>
        {(t) => (
          <>
            <div class="room-list-empty-title">{t().title}</div>
            <div>{t().hint}</div>
          </>
        )}
      </Show>
    </div>
  );
}

/** A chat's verification code (its latest message's) as a pill; clicking it copies the code, not opening the chat. */
function CodePill(props: { code: string }) {
  function copy(e: Event) {
    e.stopPropagation();
    navigator.clipboard.writeText(props.code).then(() => showToast(`Copied ${props.code}`), () => showError("Couldn't copy"));
  }
  return (
    <span
      class="room-code"
      role="button"
      tabindex="0"
      title={`Copy ${props.code}`}
      aria-label={`Copy ${props.code}`}
      onClick={copy}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), copy(e))}
    >
      {props.code}
      <Icon name="copy" size={13} />
    </span>
  );
}

/**
 * In People, a person with two or more chats shows a chip per network's chat under their name, in place of the message
 * preview. A chip opens that chat (and moves the contact card, if it's open, to this person); the row itself opens the
 * newest chat and the contact card.
 */
function PersonChats(props: { room: ChatRow }) {
  const openChat = (roomId: string) => {
    if (contactOpen()) followContact(roomId);
    openRoom(roomId).catch((err) => console.warn(err));
  };
  return (
    <span class="room-person-chats">
      <For each={props.room.person?.chats ?? []}>
        {(chat) => (
          <span
            class="room-person-chip"
            role="button"
            tabindex="0"
            title={chat.name}
            onClick={(e) => (e.stopPropagation(), openChat(chat.roomId))}
            onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), e.stopPropagation(), openChat(chat.roomId))}
          >
            <Show when={chat.networks[0]}>{(network) => <NetworkBadge network={network()} size={16} outline={false} />}</Show>
            {chatLabel(chat)}
          </span>
        )}
      </For>
    </span>
  );
}

function SectionHeader(props: { label: string; top: number }) {
  return (
    <div class="section-header" style={{ transform: `translateY(${props.top}px)`, height: `${HEADER}px` }}>
      {props.label}
    </div>
  );
}

function RoomRow(props: { room: ChatRow; top: number; parent: string | null; getEntries: () => ListRow[] }) {
  const unread = () => props.room.unread > 0 || props.room.mentions > 0 || props.room.markedUnread;
  const preview = () => {
    const p = props.room.preview;
    if (!p) return "";
    if (p.own) return `You: ${p.text}`;
    return props.room.isDm || !p.sender ? p.text : `${p.sender}: ${p.text}`;
  };
  // Who is typing here: "typing…" shows in the accent colour in place of the preview, like WhatsApp and Telegram.
  const typing = () => (props.room.invited ? null : typingIn(props.room, session.listTyping()));
  function open(e: MouseEvent) {
    // Ctrl (or Cmd) + click starts selecting chats or picks this one, Shift + click picks the range from the last pick.
    if (canSelect(props.room) && (e.ctrlKey || e.metaKey)) return toggleSelected(props.room);
    if (canSelect(props.room) && e.shiftKey) return extendSelection(props.getEntries().map((x) => x.row), props.room.id);
    if (isSelecting()) return toggleSelected(props.room);
    openListRow(props.room);
  }
  // A click keeps the focus on the list itself (the rows aren't tab stops) and moves the ring's row here.
  function pressed(e: MouseEvent) {
    e.preventDefault();
    pointerFocus = true;
    setRing(false);
    setFocusedId(props.room.id);
    (e.currentTarget as HTMLElement).closest<HTMLElement>(".room-list")?.focus({ preventScroll: true });
    pointerFocus = false;
    // Dragging the row (or the selected chats it is one of): onto a folder, the pinned circles or the plain list.
    if ((e.target as HTMLElement).closest(".row-action, .room-code, .room-person-chip") || inPeople()) return;
    const listed = [...session.pinned.map((row) => ({ row, parent: null })), ...props.getEntries()];
    pressRow(e, dragItems({ row: props.room, parent: props.parent }, new Set(pickedIds()), listed));
  }
  const folderOpen = () => (props.room.folder ? isFolderOpen(props.room.folder.id) : false);
  // The folder the row is, or is under: a drop on either moves into it, and both light up.
  const dropFolder = () => props.room.folder?.id ?? props.parent ?? undefined;
  const droppingHere = () => {
    const over = dropHover();
    return over?.kind === "folder" && over.id === dropFolder();
  };
  const carried = () => dragged()?.items.some((i) => i.row.id === props.room.id) ?? false;
  // The hover buttons: not on folders, invites, People's rows or while selecting, and not while the row is swiped.
  const actions = () => canAct(props.room) && !(props.room.person && inPeople()) && !isSelecting();
  const action = (run: () => void) => (e: MouseEvent) => {
    e.stopPropagation();
    run();
  };

  // Swiping the row with two fingers on the touchpad (wheel events with deltaX): see lib/swipe.ts.
  const [offset, setOffset] = createSignal(0);
  const [dragging, setDragging] = createSignal(false);
  let idle: ReturnType<typeof setTimeout> | undefined;
  let quietUntil = 0;
  function finishSwipe() {
    const swipe = swipeAt(offset());
    setDragging(false);
    setOffset(0);
    if (!swipe) return;
    quietUntil = Date.now() + cooldownMs();
    runSwipe(swipe, props.room);
  }
  function onWheel(e: WheelEvent) {
    if (isSelecting() || !canSwipe(props.room)) return;
    // The touchpad's momentum goes on after an action: it isn't a new swipe, and mustn't scroll sideways either.
    if (Date.now() < quietUntil) return void (Math.abs(e.deltaX) > Math.abs(e.deltaY) && e.preventDefault());
    const next = offsetAfterWheel(offset(), e);
    if (next === null) return;
    e.preventDefault();
    setDragging(true);
    setOffset(next);
    clearTimeout(idle);
    idle = setTimeout(finishSwipe, IDLE_MS);
  }
  onCleanup(() => clearTimeout(idle));
  // Solid's `onWheel` would be passive-or-not by the browser's rule; this one must be able to stop the page's own
  // sideways scrolling.
  const swipeable = (el: HTMLElement) => el.addEventListener("wheel", onWheel, { passive: false });
  const pending = () => swipeAt(offset());

  return (
    <div class="room-swipe" style={{ transform: `translateY(${props.top}px)`, height: `${rowHeight()}px` }} ref={swipeable}>
      <Show when={offset() !== 0}>
        <div class="swipe-bg" classList={{ read: offset() > 0, archive: offset() < 0, past: pending() !== null }}>
          <span class="swipe-label">
            <Icon name={offset() > 0 ? "check" : "archive"} size={20} />
            {swipeLabel(offset() > 0 ? "toggleRead" : "toggleArchive", props.room)}
            <Show when={pending() !== null}>
              <Icon name="check" size={16} />
            </Show>
          </span>
        </div>
      </Show>
    <button
      class="room-row"
      classList={{
        unread: unread(),
        muted: props.room.muted,
        selected: !props.room.folder && session.openRoomId() === props.room.roomId,
        picked: isSelected(props.room.id),
        dragging: dragging(),
        focused: ring() && listFocused() && focusedId() === props.room.id,
        "has-actions": actions() && offset() === 0,
        "has-code": !!props.room.code,
        "in-folder": props.parent !== null,
        "drop-over": droppingHere(),
        carried: carried(),
      }}
      data-drop-folder={dropFolder()}
      aria-expanded={props.room.folder ? folderOpen() : undefined}
      style={{ transform: `translateX(${offset()}px)` }}
      tabindex="-1"
      data-row-id={props.room.id}
      onMouseDown={pressed}
      onClick={open}
      onContextMenu={(e) => openChatMenu(e, props.room)}
    >
      <Show when={props.room.folder}>
        <span class="folder-chevron" classList={{ open: folderOpen() }} title={`${folderOpen() ? "Collapse" : "Expand"} (${folderOpen() ? "Left" : "Right"})`} aria-hidden="true">
          <Icon name="chevronRight" size={14} />
        </span>
      </Show>
      <span class="row-avatar">
        <Avatar size={rowAvatar()} id={props.room.id} name={props.room.name} avatar={props.room.avatar} network={props.room.network} folder={!!props.room.folder} />
        <Show when={isSelected(props.room.id)}>
          <span class="row-check" aria-label="Selected">
            <Icon name="check" size={22} />
          </span>
        </Show>
        <Show when={props.room.folder}>
          {(folder) => (
            <span class="folder-count" title={`${folder().chatCount} chats`}>
              {folder().chatCount}
            </span>
          )}
        </Show>
      </span>
      <div class="room-text">
        <div class="room-line">
          <span class="room-name">{props.room.name}</span>
          <Show when={props.room.latestMessage}>{(ts) => <span class="room-time">{listTime(ts())}</span>}</Show>
        </div>
        <div class="room-line">
          <Show
            when={(props.room.person?.chats.length ?? 0) >= 2 && session.selection().view === "people" && typing() === null}
            fallback={
              <span class="room-preview" classList={{ typing: typing() !== null }}>
                {props.room.invited ? "Invited you" : typing() ? previewTypingText(typing()!, props.room) : preview()}
              </span>
            }
          >
            <PersonChats room={props.room} />
          </Show>
          <Show when={props.room.code}>{(code) => <CodePill code={code()} />}</Show>
          <Show when={props.room.reminderAt}>
            {(at) => (
              <span class="room-reminder" title="Reminder">
                <Icon name="clock" size={13} />
                {reminderTime(at())}
              </span>
            )}
          </Show>
          <Show when={props.room.muted}>
            <span class="room-muted" title="Muted">
              <Icon name="mutedBell" size={14} />
            </span>
          </Show>
          <Show when={unread()}>
            <span class="room-badge" classList={{ dot: !badgeText(props.room.unread, props.room.mentions) }}>
              {badgeText(props.room.unread, props.room.mentions)}
            </span>
          </Show>
        </div>
      </div>
      <Show when={actions() && offset() === 0}>
        <span class="row-actions">
          <span
            class="row-action"
            role="button"
            title={`${hasUnread(props.room) ? "Mark as read" : "Mark as unread"} (${SHORTCUT_HINTS.toggleRead})`}
            aria-label={hasUnread(props.room) ? "Mark as read" : "Mark as unread"}
            onClick={action(() => toggleRead(props.room))}
          >
            <Icon name={hasUnread(props.room) ? "check" : "mail"} size={17} />
          </span>
          <span
            class="row-action"
            role="button"
            title={`${props.room.archived ? "Unarchive" : "Archive"} (${SHORTCUT_HINTS.archive})`}
            aria-label={props.room.archived ? "Unarchive" : "Archive"}
            onClick={action(() => toggleArchive(props.room))}
          >
            <Icon name="archive" size={17} />
          </span>
          <span
            class="row-action"
            role="button"
            title={`Snooze (${SHORTCUT_HINTS.snooze})`}
            aria-label="Snooze"
            onClick={(e) => {
              e.stopPropagation();
              const box = e.currentTarget.getBoundingClientRect();
              openSnoozeMenu(props.room, { x: box.left, y: box.bottom + 2 });
            }}
          >
            <Icon name="clock" size={17} />
          </span>
        </span>
      </Show>
    </button>
    </div>
  );
}

/** What a swipe does to the chat: the single-chat call. */
function runSwipe(swipe: Swipe, room: ChatRow) {
  const action = swipeAction(swipe, room);
  if (action.kind === "read") attempt(core.setRead(action.rooms, action.read));
  else attempt(core.changeSettings({ type: "archive", room: action.room, archived: action.archived }));
}

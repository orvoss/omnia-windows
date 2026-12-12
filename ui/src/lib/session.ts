// The app's state, kept from the core's events. Lists are Solid stores patched by the core's diffs, so a new
// message only re-renders the rows it touches.

import { batch, createSignal } from "solid-js";
import { createStore, produce, reconcile } from "solid-js/store";
import { applyDiff } from "./diff";
import { nextFolderChats, refillFolders, withFolderChats, withFolderChatsIn, type FolderChats } from "./chatListWire";
import type { SendVia } from "./merged";
import { core, errorText, type CoreEvent, type ChatRow, type EventEntry, type ListFilter, type Network, type SyncState, type TimelineEntry, type Verification, type VerifyState, type View } from "./core";
import { setNsfwFromCore, refreshNsfw } from "./nsfw";
import { syncMessageVisibility } from "./messageVisibility";
import { showError } from "./overlays";
import type { TgComments, TgExtras } from "./telegram";
import { handleThreadEvent } from "./thread";
import { setScheduled } from "./scheduled";
import { handleLoginEvent, resetLogins } from "./networkLogin";
import { resetSearch } from "./search";
import { setAppearance } from "./appearance";
import { loadTranslationInfo, resetTranslation } from "./translation";

export type Screen = "starting" | "signIn" | "inbox";

const [screen, setScreen] = createSignal<Screen>("starting");
const [userId, setUserId] = createSignal<string | null>(null);
const [sync, setSync] = createSignal<SyncState>("idle");
const [verification, setVerification] = createSignal<Verification>("unknown");
/** Verifying with another device, while its dialog is open. */
const [deviceVerification, setDeviceVerification] = createSignal<VerifyState | null>(null);
export { setDeviceVerification };
const [roomsLoaded, setRoomsLoaded] = createSignal(false);
const [rooms, setRooms] = createStore<ChatRow[]>([]);
const [pinned, setPinned] = createStore<ChatRow[]>([]);
const [unreadTotal, setUnreadTotal] = createSignal(0);
const [networks, setNetworks] = createSignal<Network[]>([]);
/** What the chat list shows: a view, maybe filtered to a network and by the filter chips. (Folders open in place in the list.) */
export type ListSelection = { view: View; network: Network | null; filters: ListFilter[] };
const INBOX: ListSelection = { view: "inbox", network: null, filters: [] };
const [selection, setSelection] = createSignal<ListSelection>(INBOX);
/** omnia's synced settings by type name (`hidden`, `folders`, ...), as the core parsed them. */
const [settings, setSettings] = createStore<Record<string, unknown>>({});

const [openRoomId, setOpenRoomId] = createSignal<string | null>(null);
const [generation, setGeneration] = createSignal<number | null>(null);
const [opening, setOpening] = createSignal(false);
const [openError, setOpenError] = createSignal<string | null>(null);
const [timeline, setTimeline] = createStore<TimelineEntry[]>([]);
const [paginating, setPaginating] = createSignal(false);
const [atStart, setAtStart] = createSignal(false);
/** Who is typing in the open chat. */
const [typing, setTyping] = createSignal<string[]>([]);
/** Who is typing in the chats the list shows, by room (the preview says so in place of the message). */
const [listTyping, setListTyping] = createSignal<Record<string, string[]>>({});
/** Where new messages of the open chat can go, when it is a merged chat. */
const [sendVia, setSendVia] = createSignal<SendVia | null>(null);
/** What the composer is doing besides a new message: replying to one, or editing one of the user's. */
export type ComposerMode = { kind: "reply"; entry: EventEntry } | { kind: "edit"; entry: EventEntry } | null;
/** What omnia's server found the Telegram bridge dropped from the open chat's messages, by event id (lib/telegram.ts). */
const [telegramExtras, setTelegramExtras] = createStore<Record<string, TgExtras>>({});
/** The latest live comments of the post whose comments are open (from the bridged discussion group's Matrix room). */
const [liveComments, setLiveComments] = createSignal<{ roomId: string; eventId: string; comments: TgComments } | null>(null);
const [composerMode, setComposerMode] = createSignal<ComposerMode>(null);
/** The open chat was opened at one of its messages (a focused timeline): no new messages arrive, newer ones page in
 * going down, and sending goes back to the live chat first. */
const [focused, setFocused] = createSignal(false);
/** A message to scroll to and flash once it's in the timeline (after a chat opens at it). */
const [pendingFocus, setPendingFocus] = createSignal<string | null>(null);
/** The photo or video open in the media viewer (its entry's id). */
const [viewing, setViewing] = createSignal<string | null>(null);
/** Status banners closed this session (`status.ts` `alertKey`): back when the network's state changes. */
const [dismissedAlerts, setDismissedAlerts] = createSignal<ReadonlySet<string>>(new Set());
/** The newest generation the core has given out that this window knows of; older ones are stale. */
let newestGeneration = 0;
/** Monotonic sequence for open/close requests so an earlier in-flight open can never commit over a newer one. */
let openSeq = 0;

export const session = {
  screen,
  userId,
  sync,
  verification,
  deviceVerification,
  roomsLoaded,
  rooms,
  pinned,
  unreadTotal,
  networks,
  selection,
  settings,
  openRoomId,
  generation,
  opening,
  openError,
  timeline,
  paginating,
  atStart,
  typing,
  listTyping,
  sendVia,
  telegramExtras,
  liveComments,
  composerMode,
  viewing,
  focused,
  pendingFocus,
  dismissedAlerts,
};

export { setComposerMode, setViewing, setPendingFocus, setLiveComments };

export function dismissAlert(key: string) {
  setDismissedAlerts(new Set([...dismissedAlerts(), key]));
}

// The chat list is patched by diffs, so a missed event (or one applied to the wrong list) would leave it wrong for
// good: chats twice, chats that were hidden still there. When the count jumps or the list doesn't match, ask the core
// for the whole list (once until it comes).
let chatListSeq: number | null = null;
let chatListAsked = false;
/** Each folder's chats as the core last sent them (they come apart from the folder rows, only when they change). */
let folderChats: FolderChats = {};

function checkChatList(seq: number, reset: boolean, length: number, missingFolders: readonly string[] = []) {
  const followsOn = reset || (chatListSeq !== null && seq === chatListSeq + 1);
  chatListSeq = seq;
  if (reset) chatListAsked = false;
  let problem: string | null = null;
  if (!followsOn) problem = "an update was missed";
  else if (rooms.length !== length) problem = `${rooms.length} rows instead of ${length}`;
  else if (new Set(rooms.map((r) => r.id)).size !== rooms.length) problem = "a row is there twice";
  else if (missingFolders.length > 0) problem = `no chats for folder ${missingFolders[0]}`;
  if (problem && !chatListAsked) {
    chatListAsked = true;
    console.warn(`The chat list is out of step (${problem}); asking for it again`);
    core.resendChatList(problem).catch(() => (chatListAsked = false));
  }
}

function resetSession() {
  openSeq++;
  chatListSeq = null;
  chatListAsked = false;
  folderChats = {};
  batch(() => {
    setUserId(null);
    setSync("idle");
    setVerification("unknown");
    setRoomsLoaded(false);
    setRooms(reconcile([]));
    setPinned(reconcile([]));
    setUnreadTotal(0);
    setNetworks([]);
    setSelection(INBOX);
    setSettings(reconcile({}));
    setScheduled([]);
    setListTyping({});
    setDismissedAlerts(new Set<string>());
    clearTimeline();
    setOpenRoomId(null);
  });
}

function clearTimeline() {
  setGeneration(null);
  setOpening(false);
  setOpenError(null);
  setTimeline(reconcile([]));
  setPaginating(false);
  setAtStart(false);
  setTyping([]);
  setSendVia(null);
  setTelegramExtras(reconcile({}));
  setLiveComments(null);
  setComposerMode(null);
  setViewing(null);
  setFocused(false);
}

export function signedIn(user: string) {
  setUserId(user);
  // The core may still show the view of an earlier page load: start from the inbox on both sides.
  setSelection(INBOX);
  core.setChatListView("inbox", null, [], null).catch(() => {});
  setScreen("inbox");
  refreshNsfw();
  syncMessageVisibility();
  void loadTranslationInfo();
}

export function signedOut() {
  resetSession();
  resetLogins();
  resetSearch();
  resetTranslation();
  setScreen("signIn");
}

export function handleCoreEvent(event: CoreEvent) {
  switch (event.type) {
    case "sync":
      setSync(event.state);
      break;
    case "verification":
      setVerification(event.state);
      break;
    case "deviceVerification":
      setDeviceVerification(event.state);
      break;
    case "chatList": {
      // Folder rows come without their chats, and the pinned chats only when they changed: put both back.
      const changed = event.folderChats;
      folderChats = nextFolderChats(folderChats, changed);
      const missing: string[] = [];
      const diffs = event.diffs.map((d) => withFolderChatsIn(d, folderChats, missing));
      const pinnedRows = event.pinned?.map((r) => withFolderChats(r, folderChats, missing));
      batch(() => {
        setRooms(
          produce((list) => {
            diffs.forEach((d) => applyDiff(list, d));
            if (changed) refillFolders(list, changed);
          }),
        );
        if (pinnedRows) setPinned(reconcile(pinnedRows, { key: "id" }));
        else if (changed) setPinned(produce((list) => refillFolders(list, changed)));
        checkChatList(event.seq, event.diffs[0]?.op === "reset", event.length, missing);
        setUnreadTotal(event.unreadTotal);
        setNetworks(event.networks);
      });
      break;
    }
    case "accountData":
      setSettings(event.name, reconcile(event.value));
      break;
    case "appearance":
      setAppearance(event.appearance);
      break;
    case "sendLater":
      setScheduled(event.scheduled);
      break;
    case "roomListLoading":
      setRoomsLoaded(event.loaded);
      break;
    case "timeline": {
      // The core sends a chat's first page (Reset) before `open_room` returns its generation. Adopt a newer
      // generation for the active room when none is adopted yet or when a new Reset arrives, so a rapid switch
      // (e.g. A → B → A) can never drop the newer generation's initial Reset. Older generations are ignored.
      const isReset = event.diffs[0]?.op === "reset";
      if (event.roomId === openRoomId() && event.generation > newestGeneration && (generation() === null || isReset)) {
        batch(() => {
          adoptGeneration(event.generation);
          setOpening(false);
          setOpenError(null);
        });
      }
      if (event.generation !== generation()) return;
      setTimeline(produce((list) => event.diffs.forEach((d) => applyDiff(list, d))));
      break;
    }
    case "paginating":
      if (event.generation !== generation()) return;
      batch(() => {
        setPaginating(event.running);
        setAtStart(event.atStart);
      });
      break;
    case "typing":
      if (event.generation === generation()) setTyping(event.names);
      break;
    case "listTyping":
      setListTyping(event.typing);
      break;
    case "sendVia":
      if (event.generation === generation()) setSendVia({ options: event.options, selected: event.selected, latestIncoming: event.latestIncoming ?? null });
      break;
    case "thread":
      handleThreadEvent(event);
      break;
    case "nsfw":
      setNsfwFromCore(event.on);
      break;
    case "telegramExtras":
      if (event.generation === generation()) setTelegramExtras(event.messages);
      break;
    case "telegramComments":
      setLiveComments({ roomId: event.roomId, eventId: event.eventId, comments: event.comments });
      break;
    case "networkLogin":
    case "networkLoginClosed":
      handleLoginEvent(event);
      break;
    case "signedOut":
      signedOut();
      break;
  }
}

function adoptGeneration(next: number) {
  newestGeneration = Math.max(newestGeneration, next);
  setGeneration(next);
}

/** Opens a chat on the right. Throws the core's error sentence. Clicking a failed/unloaded open chat retries it. */
export async function openRoom(roomId: string, options?: { retry?: boolean }): Promise<void> {
  if (
    roomId === openRoomId() &&
    !focused() &&
    !options?.retry &&
    openError() === null &&
    (generation() !== null || opening())
  ) {
    return;
  }
  await open(roomId, null);
}

/** Retries opening the currently selected chat after an error or stall. */
export async function retryOpenRoom(): Promise<void> {
  const room = openRoomId();
  if (room) await open(room, null);
}

/** Opens a chat (this one or another) at one of its messages, which is scrolled to and flashed once it loads. */
export async function openRoomAt(roomId: string, eventId: string): Promise<void> {
  setPendingFocus(eventId);
  try {
    await open(roomId, eventId);
  } catch (e) {
    // The message couldn't be found: show the live chat rather than an empty one, and say why.
    setPendingFocus(null);
    await open(roomId, null).catch(() => {});
    throw e;
  }
}

/** Back from a chat opened at a message to the live chat (at its newest message). */
export async function backToLive(): Promise<void> {
  const room = openRoomId();
  if (room && focused()) await open(room, null);
}

/** The open chat's generation for sending: the live chat's, going back to it first if it was opened at a message. */
export async function liveGeneration(): Promise<number | null> {
  if (focused()) await backToLive();
  return generation();
}

async function open(roomId: string, at: string | null): Promise<void> {
  const seq = ++openSeq;
  const previous = generation();
  batch(() => {
    clearTimeline();
    setOpenRoomId(roomId);
    setFocused(at !== null);
    setOpening(true);
  });
  if (previous !== null) core.closeRoom(previous).catch(() => {});
  let next: number;
  try {
    next = at === null ? await core.openRoom(roomId) : await core.openRoomAt(roomId, at);
  } catch (e) {
    if (seq === openSeq) {
      batch(() => {
        setOpening(false);
        setOpenError(errorText(e));
      });
    }
    throw e;
  }
  // Another open or close may have started while this one was in flight (even for the same room).
  if (seq !== openSeq || openRoomId() !== roomId) {
    if (next > 0) {
      newestGeneration = Math.max(newestGeneration, next);
      core.closeRoom(next).catch(() => {});
    }
    return;
  }
  // `0` means the core already dropped this request because a newer open superseded it.
  if (next === 0) return;
  batch(() => {
    setOpening(false);
    setOpenError(null);
    if (generation() !== next) adoptGeneration(next);
  });
}

export function closeRoom() {
  openSeq++;
  const previous = generation();
  batch(() => {
    clearTimeline();
    setOpenRoomId(null);
  });
  if (previous !== null) core.closeRoom(previous).catch(() => {});
}

/** Shows a view (the inbox with a network filter for a network's entry). Chips stay on. */
export function selectView(view: View, network: Network | null = null) {
  select({ ...selection(), view, network });
}

/** Turns a filter chip on or off. People and Groups can't both be on: turning one on turns the other off. */
export function toggleFilter(filter: ListFilter) {
  const current = selection().filters;
  const opposite: Partial<Record<ListFilter, ListFilter>> = { people: "groups", groups: "people" };
  const filters = current.includes(filter)
    ? current.filter((f) => f !== filter)
    : [...current.filter((f) => f !== opposite[filter]), filter];
  select({ ...selection(), filters });
}

export function clearFilters() {
  select({ ...selection(), filters: [] });
}

function select(next: ListSelection) {
  setSelection(next);
  core.setChatListView(next.view, next.network, next.filters, null).catch(showError);
}

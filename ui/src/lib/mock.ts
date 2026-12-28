// A fake core for working on the UI without an account: `VITE_OMNIA_MOCK=1 npm run dev`. Dev builds only.

import type { ScheduledMessage } from "./sendLater";
import { DEFAULT_APPEARANCE, type Appearance } from "./appearance";
import type { LibraryTheme, VsCodeTheme } from "./vscode-theme";
import type { GeminiKeyCheck, TranslationChange, TranslationInfo } from "./translation";
import { COMMENT_UPLOAD_MAX } from "./telegram";
import type { PressAnswer, TgComment, TgComments, TgExtras, TgLinkedChat, TgTop } from "./telegram";
import { NETWORKS } from "./networks";
import type { LoginContent, LoginEvent } from "./networkLogin";
import type { MuteDuration, WebLoginEvent, WebLoginKind } from "./core";
import type { MessageResult, SearchPage } from "./search";
import type { BridgeContact, NewChatNetwork } from "./core";
import type { MergeGroup, AdReport, AdSettings, BlockedUser, HiddenAd, FoundPerson, Session, Space, SpaceChild, ChatRow, CoreEvent, MergeCandidates, SendViaOption, DesktopChange, DesktopSettings, LinkPreview, LinkTarget, MemberInfo, NotificationMode, PinnedMessage, RoomDetails, ThreadSummary, ListFilter, Network, ServerStatus, SettingsChange, TimelineEntry, View } from "./core";

type Handler = (event: CoreEvent) => void;
const handlers = new Set<Handler>();
const emit = (event: CoreEvent) => setTimeout(() => handlers.forEach((h) => h(event)), 0);

const names = ["Ana Souza", "Family", "Ben Carter", "Climbing crew", "Mum", "Work chat", "Priya", "Tom", "Book club"];
const now = Date.now();
const HOUR = 60 * 60 * 1000;
const mockNetworks: (Network | null)[] = ["whatsapp", "signal", "telegram", "gmessages", "instagram", "meta", "discord", "linkedin", null];
const roomId = (i: number) => `!room${i}:example.com`;

// The chats as the SDK would have them, before omnia arranges them.
const rooms: ChatRow[] = Array.from({ length: 40 }, (_, i) => ({
  id: roomId(i),
  roomId: roomId(i),
  mergedRoomIds: [],
  avatar: null,
  network: mockNetworks[i % mockNetworks.length],
  mergedNetworks: [],
  pinned: [0, 1, 4, 6].includes(i),
  lowPriority: i >= 30 && i < 34,
  muted: i === 11 || i === 12,
  notifications: i % 4 === 0 ? i + 1 : 0,
  archived: false,
  reminderAt: null,
  snoozed: false,
  folder: null,
  code: i === 9 ? "482913" : null,
  name: `${names[i % names.length]}${i >= names.length ? ` ${i}` : ""}`,
  isDm: i % 3 !== 1,
  invited: i === 7,
  unread: i % 4 === 0 ? i + 1 : 0,
  mentions: i === 4 ? 2 : 0,
  markedUnread: i === 5,
  preview: { sender: names[(i + 2) % names.length], own: i % 5 === 2, text: i === 9 ? "Your verification code is 482913" : "See you at the usual place around seven?" },
  latestMessage: now - i * 3.7 * HOUR,
}));

// A few people on more than one network (Ana: WhatsApp, Telegram, Signal and Instagram; Mum: Instagram, WhatsApp and
// Telegram; Ben: Telegram and Signal), and names that sort under accents and under "#".
const asNetwork: [number, Network][] = [[13, "whatsapp"], [18, "telegram"], [27, "signal"], [31, "telegram"], [36, "instagram"], [11, "signal"]];
for (const [i, network] of asNetwork) rooms[i].network = network;
rooms[33].name = "+61 400 555 123";
rooms[35].name = "Émile Zola";
rooms[17].name = "élodie";

/**
 * `?messy` in the page's address: data that breaks tidy layouts (very long and right-to-left names, a word that can't
 * wrap, four-digit counts, everything unread).
 */
if (typeof location !== "undefined" && new URLSearchParams(location.search).has("messy")) {
  const long = "Neighbourhood Watch, Bin Night Reminders and Lost Cats of the Upper North Shore";
  rooms.forEach((r, i) => Object.assign(r, { unread: r.unread + 1200 + i, notifications: r.muted ? 0 : 1200 + i }));
  rooms[0].name = long;
  rooms[2].name = "👨‍👩‍👧‍👦🎉🏖️ Family holiday 2027 🎉🏖️👨‍👩‍👧‍👦";
  rooms[12].name = "عائلة الأحمد والأصدقاء في سيدني";
  rooms[13].name = long;
  rooms[13].preview = { sender: long, own: false, text: "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichen".repeat(3) };
  rooms[16].name = "x".repeat(90);
}

// omnia's settings, in memory (what the account data would hold).
type MockFolder = { id: string; name: string; rooms: string[]; muted: boolean; pinned: boolean };
const archived = new Set([roomId(20), roomId(21), roomId(22)]);
const hidden = new Set([roomId(25)]);
const hiddenFolders = new Set<string>();
let folders: MockFolder[] = [
  { id: "climbing", name: "Climbing", rooms: [roomId(3), roomId(11), roomId(15)], muted: false, pinned: false },
  { id: "friends", name: "Friends", rooms: [roomId(2), roomId(8), roomId(10)], muted: false, pinned: true },
  { id: "work", name: "Work", rooms: [roomId(5), roomId(14)], muted: false, pinned: false },
];
const reminders = new Map<string, number>([
  [roomId(9), now + 2 * HOUR],
  [roomId(2), new Date(now + 24 * HOUR).setHours(9, 0, 0, 0)],
]);
/** The chats that are snoozed (a reminder that hides the chat until its time). */
const snoozed = new Set<string>();
const mutedUntil = new Map<string, number>();
const chatNames = new Map<string, string>();
const chatPhotos = new Map<string, string>();

// Merged chats: the main room's id and the rooms merged into it.
const merges = new Map<string, string[]>();
/** The main room of the merged chat `room` is in (itself if it isn't merged). */
const mainOf = (room: string) => [...merges].find(([main, others]) => main === room || others.includes(room))?.[0] ?? room;
const chatRooms = (main: string) => [main, ...(merges.get(main) ?? [])];

// People: the user's corrections (`contacts`): named or joined people, and chats that are never put with others by name.
type MockContact = { id: string; name: string | null; rooms: string[] };
let contacts: MockContact[] = [];
const apartRooms = new Set<string>();

let selection: { view: View; network: Network | null; filters: ListFilter[]; folder: string | null } = { view: "inbox", network: null, filters: [], folder: null };

const matchesFilter: Record<ListFilter, (r: ChatRow) => boolean> = {
  unread: (r) => r.unread > 0 || r.mentions > 0 || r.notifications > 0 || r.markedUnread,
  people: (r) => r.isDm,
  groups: (r) => !r.isDm,
  favourites: (r) => r.pinned,
};

const status: ServerStatus = {
  checkedAt: now - 60 * 1000,
  networks: {
    whatsapp: { state: "connected", message: null, account: "+61 400 000 000", since: now - 50 * HOUR, lastMessageAt: now - 0.1 * HOUR, usualGapMs: null },
    instagram: { state: "needsLogin", message: "Session expired", account: "test", since: now - 3 * HOUR, lastMessageAt: now - 3 * HOUR, usualGapMs: null },
    signal: { state: "quiet", message: null, account: null, since: now - 30 * HOUR, lastMessageAt: now - 30 * HOUR, usualGapMs: 2 * HOUR },
    telegram: { state: "connected", message: null, account: "@test", since: now - 90 * HOUR, lastMessageAt: now - 0.5 * HOUR, usualGapMs: null },
  },
};

/** The rooms with each merged chat as its main room's row; the rooms merged into it are gone from the list. */
function collapse(list: ChatRow[]): ChatRow[] {
  const inside = new Set([...merges.values()].flat());
  return list
    .filter((r) => !inside.has(r.roomId))
    .map((r) => {
      const others = (merges.get(r.roomId) ?? []).flatMap((id) => list.filter((x) => x.roomId === id));
      if (others.length === 0) return r;
      const all = [r, ...others];
      return {
        ...r,
        mergedRoomIds: others.map((x) => x.roomId),
        mergedNetworks: others.flatMap((x) => (x.network ? [x.network] : [])),
        unread: all.reduce((n, x) => n + x.unread, 0),
        mentions: all.reduce((n, x) => n + x.mentions, 0),
        notifications: all.reduce((n, x) => n + x.notifications, 0),
        latestMessage: Math.max(...all.map((x) => x.latestMessage ?? 0)),
      };
    });
}

/** The rows of the current view, much simplified from the core's arrange.rs: merged chats are only a row with the merged rooms' sums, no unarchive on a newer message. */
function arrange(): { rows: ChatRow[]; pinned: ChatRow[] } {
  const { view, network, filters, folder: openFolder } = selection;
  const filtered = network !== null || filters.length > 0;
  const chats = collapse(rooms.map((r) => ({ ...r, name: chatNames.get(r.roomId) ?? r.name, avatar: chatPhotos.get(r.roomId) ?? r.avatar, archived: archived.has(r.roomId), reminderAt: reminders.get(r.roomId) ?? null, snoozed: snoozed.has(r.roomId) })))
    .filter((r) => !network || r.network === network)
    .filter((r) => filters.every((f) => matchesFilter[f](r)));
  const inFolder = (r: ChatRow) => folders.find((f) => f.rooms.includes(r.roomId));
  const isHidden = (r: ChatRow) => hidden.has(r.roomId) || hiddenFolders.has(inFolder(r)?.id ?? "");

  let shown: ChatRow[];
  // A snoozed chat is left out of every list but Reminders (the core's arrange.rs also brings it back at its time).
  const awake = (r: ChatRow) => !r.snoozed;
  if (view === "reminders") shown = chats.filter((r) => r.reminderAt !== null).sort((a, b) => a.reminderAt! - b.reminderAt!);
  else if (openFolder) shown = chats.filter((r) => !r.archived && awake(r) && inFolder(r)?.id === openFolder);
  else if (view === "hidden") shown = withFolders(chats.filter(isHidden));
  else if (view === "people") shown = peopleOf(chats.filter((r) => r.isDm && !r.invited && !isHidden(r)));
  else if (view === "codes") shown = chats.filter((r) => r.code !== null && !r.archived && !isHidden(r));
  else if (view === "requests") shown = chats.filter((r) => r.invited && !isHidden(r));
  else if (view === "lowPriority") shown = chats.filter((r) => r.lowPriority && !r.archived && awake(r) && !isHidden(r));
  else {
    // A chat whose latest message is a code is in Codes instead, unless pinned or in a folder.
    const list = chats.filter((r) => r.archived === (view === "archive") && awake(r) && !isHidden(r) && (view !== "inbox" || r.code === null || r.pinned || inFolder(r)));
    shown = filtered || view === "archive" ? list : withFolders(list);
  }
  if (view !== "reminders" && view !== "people") {
    const rank = (r: ChatRow) => (r.pinned ? 0 : r.lowPriority ? 2 : 1);
    shown.sort((a, b) => rank(a) - rank(b) || (b.latestMessage ?? 0) - (a.latestMessage ?? 0));
  }
  const circles = view === "inbox" && !filtered && !openFolder;
  return circles
    ? { pinned: shown.filter((r) => r.pinned), rows: shown.filter((r) => !r.pinned) }
    : { pinned: [], rows: shown };
}

/** One entry per person: chats grouped by the user's contacts, else by name (a trailing number is ignored), newest first. */
function peopleOf(list: ChatRow[]): ChatRow[] {
  const roomsOf = (r: ChatRow) => [r.roomId, ...r.mergedRoomIds];
  const contactOf = (r: ChatRow) => contacts.find((c) => roomsOf(r).some((id) => c.rooms.includes(id)));
  const groups = new Map<string, ChatRow[]>();
  for (const r of list) {
    const contact = contactOf(r);
    const key = contact ? `contact:${contact.id}` : roomsOf(r).some((id) => apartRooms.has(id)) ? `room:${r.roomId}` : `name:${r.name.replace(/ \d+$/, "").toLowerCase()}`;
    groups.set(key, [...(groups.get(key) ?? []), r]);
  }
  return [...groups.values()]
    .map((members) => {
      const networks = (r: ChatRow) => [...new Set([...(r.network ? [r.network] : []), ...r.mergedNetworks])];
      const newestFirst = [...members].sort((a, b) => (b.latestMessage ?? 0) - (a.latestMessage ?? 0));
      const contact = contactOf(newestFirst[0]);
      // Like the core: of several chats on one network only the newest is kept, unless the user put them in the contact.
      const covered = new Set<string>();
      const chats = newestFirst.filter((r) => {
        const slot = networks(r).join("+");
        const fresh = !covered.has(slot);
        covered.add(slot);
        return fresh || (contact !== undefined && roomsOf(r).some((id) => contact.rooms.includes(id)));
      });
      return {
        ...chats[0],
        name: contact?.name ?? chats[0].name,
        mergedNetworks: chats.length > 1 ? [...new Set(chats.flatMap(networks))] : chats[0].mergedNetworks,
        unread: chats.reduce((n, r) => n + r.unread, 0),
        mentions: chats.reduce((n, r) => n + r.mentions, 0),
        notifications: chats.reduce((n, r) => n + r.notifications, 0),
        markedUnread: chats.some((r) => r.markedUnread),
        person: {
          contactName: contact?.name ?? null,
          chats: chats.map((r) => ({ roomId: r.roomId, networks: networks(r), name: r.name, roomIds: roomsOf(r), phone: r.network === "whatsapp" ? "+61400123456" : null, latestMessage: r.latestMessage })),
        },
      };
    })
    .sort((a, b) => (b.latestMessage ?? 0) - (a.latestMessage ?? 0));
}

/** The mock's `contacts` changes: naming a person, putting chats together, and "Not this person". */
function changeContacts(change: SettingsChange): boolean {
  const holding = (rooms: string[]) => contacts.find((c) => c.rooms.some((id) => rooms.includes(id)));
  switch (change.type) {
    case "setContactName": {
      const name = change.name?.trim() || null;
      const existing = holding(change.rooms);
      if (existing) existing.name = name;
      else if (name) contacts.push({ id: `c${Date.now()}`, name, rooms: change.rooms });
      return true;
    }
    case "linkContact": {
      const all = [...change.rooms, ...change.otherRooms];
      const joined = contacts.filter((c) => c.rooms.some((id) => all.includes(id)));
      contacts = [...contacts.filter((c) => !joined.includes(c)), { id: joined[0]?.id ?? `c${Date.now()}`, name: joined.find((c) => c.name)?.name ?? null, rooms: [...new Set([...joined.flatMap((c) => c.rooms), ...all])] }];
      all.forEach((id) => apartRooms.delete(id));
      return true;
    }
    case "separateContact":
      contacts = contacts.map((c) => ({ ...c, rooms: c.rooms.filter((id) => !change.rooms.includes(id)) })).filter((c) => c.rooms.length >= 2 || (c.rooms.length === 1 && c.name !== null));
      change.rooms.forEach((id) => apartRooms.add(id));
      return true;
    default:
      return false;
  }
}

/** Chats in a folder become the folder's row. */
function withFolders(list: ChatRow[]): ChatRow[] {
  const out: ChatRow[] = [];
  const done = new Set<string>();
  for (const chat of list) {
    const folder = folders.find((f) => f.rooms.includes(chat.roomId));
    if (!folder) out.push(chat);
    else if (!done.has(folder.id)) {
      done.add(folder.id);
      const inside = list.filter((r) => folder.rooms.includes(r.roomId));
      const chats = [...inside].sort((a, b) => (a.pinned ? 0 : a.lowPriority ? 2 : 1) - (b.pinned ? 0 : b.lowPriority ? 2 : 1) || (b.latestMessage ?? 0) - (a.latestMessage ?? 0));
      const latest = inside.reduce((a, b) => ((b.latestMessage ?? 0) > (a.latestMessage ?? 0) ? b : a));
      const loud = inside.filter((r) => !r.muted);
      out.push({
        ...latest,
        id: `omnia_folder_${folder.id}`,
        name: folder.name,
        network: null,
        mergedNetworks: [...new Set(inside.flatMap((r) => (r.network ? [r.network] : [])))],
        isDm: false,
        invited: false,
        pinned: folder.pinned,
        lowPriority: false,
        muted: folder.muted,
        unread: loud.reduce((n, r) => n + r.unread, 0),
        mentions: loud.reduce((n, r) => n + r.mentions, 0),
        notifications: loud.reduce((n, r) => n + r.notifications, 0),
        markedUnread: loud.some((r) => r.markedUnread),
        preview: latest.preview && { ...latest.preview, text: `${latest.name}: ${latest.preview.text}` },
        reminderAt: null,
        snoozed: false,
        folder: { id: folder.id, chatCount: inside.length, chats },
        code: null,
      });
    }
  }
  return out;
}

let chatListSeq = 0;

function emitChatList() {
  const networks = [...new Set(rooms.map((r) => r.network).filter((n): n is Network => n !== null))];
  const unreadTotal = rooms.filter((r) => !hidden.has(r.roomId)).reduce((sum, r) => sum + r.notifications, 0);
  const { rows, pinned } = arrange();
  emit({ type: "chatList", seq: ++chatListSeq, diffs: [{ op: "reset", values: rows }], length: rows.length, pinned, unreadTotal, networks });
}

function emitFolders() {
  emit({ type: "accountData", name: "folders", value: { folders } });
}

let mockSpaces: Space[] = [{ roomId: "!climbing-space:example.com", name: "Climbing club", avatar: null }];

/** The account's sessions and blocked people. */
let mockSessions: Session[] = [
  { deviceId: "DESKTOP1", name: "omnia on Windows", lastSeenAt: now, lastSeenIp: "100.64.0.2", current: true, verified: true },
  { deviceId: "PHONE1", name: "omnia on Android", lastSeenAt: now - 2 * HOUR, lastSeenIp: "100.64.0.3", current: false, verified: true },
  { deviceId: "OLD1", name: null, lastSeenAt: now - 90 * 24 * HOUR, lastSeenIp: null, current: false, verified: false },
];
const mockBlocked = new Set<string>(["@spam:example.com"]);

/** The synced ad blocking settings, and an ad "hidden" since omnia started. */
let mockAds: AdSettings = { reported: [], notAds: [], hideMarked: true };
let mockHiddenAds: HiddenAd[] = [
  { eventId: "$ad1", sender: "Daily News", text: "Курс по нейросетям со скидкой 50%. Реклама. ООО «Ромашка», ИНН 7700000000", reason: { type: "marked", marker: "реклама + инн" }, hiddenAt: now - HOUR },
];
const chatThemes = new Map<string, { color: string; wallpaper: string | null; dim?: number }>();
/** The synced imported colour themes (`themes`). */
let syncedThemes: VsCodeTheme[] = [];
const emitAds = () => emit({ type: "accountData", name: "reported_ads", value: mockAds });

/** What the core does for the ad blocking changes of `change_settings`. */
function changeAds(change: SettingsChange): boolean {
  switch (change.type) {
    case "reportAd": {
      const text = (change.text ?? "").toLowerCase().match(/[\p{L}\p{N}]+/gu)?.join(" ") ?? "";
      mockAds = {
        ...mockAds,
        reported: [...mockAds.reported, { text, links: change.links, eventId: change.eventId, at: Date.now() }],
        notAds: mockAds.notAds.filter((n) => n !== change.eventId),
      };
      break;
    }
    case "removeReportedAd":
      mockAds = { ...mockAds, reported: mockAds.reported.filter((a) => !(a.at === change.at && a.text === change.text)) };
      break;
    case "notAnAd":
      mockHiddenAds = mockHiddenAds.filter((h) => h.eventId !== change.eventId);
      mockAds = { ...mockAds, notAds: [...mockAds.notAds.filter((n) => n !== change.eventId), change.eventId] };
      break;
    case "setHideMarkedAds":
      mockAds = { ...mockAds, hideMarked: change.hide };
      break;
    default:
      return false;
  }
  emitAds();
  return true;
}

/** What the core does for `change_settings`, on the in-memory settings. */
function changeSettings(change: SettingsChange) {
  if (changeAds(change)) return;
  if (changeContacts(change)) {
    emit({ type: "accountData", name: "contacts", value: { version: 1, contacts, apart: [] } });
    return emitChatList();
  }
  const folder = (id: string) => folders.find((f) => f.id === id);
  switch (change.type) {
    case "archive":
      if (change.archived) archived.add(change.room);
      else archived.delete(change.room);
      break;
    case "hide":
      change.rooms.forEach((r) => (change.hidden ? hidden.add(r) : hidden.delete(r)));
      break;
    case "hideFolder":
      if (change.hidden) hiddenFolders.add(change.folder);
      else hiddenFolders.delete(change.folder);
      break;
    case "createFolder":
      if (!change.name.trim()) throw "A folder needs a name.";
      folders = [...folders.map((f) => ({ ...f, rooms: f.rooms.filter((r) => !change.rooms.includes(r)) })), { id: `f${Date.now()}`, name: change.name.trim(), rooms: change.rooms, muted: false, pinned: false }];
      break;
    case "addToFolder":
      // A room is in one folder: it leaves the one it was in.
      if (folder(change.folder)) {
        folders = folders.map((f) => ({ ...f, rooms: f.rooms.filter((r) => !change.rooms.includes(r)) }));
        folder(change.folder)!.rooms.push(...change.rooms);
      }
      break;
    case "removeFromFolder":
      folders = folders.map((f) => ({ ...f, rooms: f.rooms.filter((r) => !change.rooms.includes(r)) })).filter((f) => f.rooms.length > 0);
      break;
    case "renameFolder": {
      const f = folder(change.folder);
      if (f) f.name = change.name;
      break;
    }
    case "pinFolder": {
      const f = folder(change.folder);
      if (f) f.pinned = change.pinned;
      break;
    }
    case "muteFolder": {
      const f = folder(change.folder);
      if (f) f.muted = change.muted;
      break;
    }
    case "deleteFolder":
      folders = folders.filter((f) => f.id !== change.folder);
      break;
    case "setChatName":
      if (change.name) chatNames.set(change.room, change.name);
      else chatNames.delete(change.room);
      break;
    case "resetChat":
      chatNames.delete(change.room);
      chatPhotos.delete(change.room);
      break;
    case "setChatPhoto":
      if (change.mxcUrl) chatPhotos.set(change.room, change.mxcUrl);
      else chatPhotos.delete(change.room);
      break;
    case "setChatTheme": {
      if (change.color) chatThemes.set(change.room, { color: change.color, wallpaper: change.wallpaper, ...(change.wallpaper && change.dim ? { dim: change.dim } : {}) });
      else chatThemes.delete(change.room);
      emit({ type: "accountData", name: "chat_themes", value: { rooms: Object.fromEntries(chatThemes) } });
      break;
    }
    case "setReminder":
      changeSettings({ type: "setReminders", chats: [{ room: change.room, name: change.name }], at: change.at, snooze: change.snooze });
      return;
    case "setReminders":
      for (const { room } of change.chats) {
        if (change.at === null) reminders.delete(room);
        else reminders.set(room, change.at);
        if (change.at !== null && change.snooze) snoozed.add(room);
        else snoozed.delete(room);
      }
      break;
    case "archiveAll":
      change.rooms.forEach((r) => (change.archived ? archived.add(r) : archived.delete(r)));
      break;
    case "mergeAll":
      change.rooms.slice(1).forEach((other) => changeSettings({ type: "merge", room: change.rooms[0], other }));
      return;
    case "merge": {
      // `other` and its whole merged chat join `room`'s chat.
      const main = mainOf(change.room);
      const absorbed = mainOf(change.other);
      if (main === absorbed) break;
      const joined = chatRooms(absorbed);
      merges.delete(absorbed);
      merges.set(main, [...chatRooms(main).slice(1), ...joined]);
      break;
    }
    case "takeOut": {
      const main = mainOf(change.room);
      const members = chatRooms(main).filter((r) => r !== change.room);
      merges.delete(main);
      // The first of the rest becomes the main room.
      if (members.length > 1) merges.set(members[0], members.slice(1));
      break;
    }
    case "unmerge":
      merges.delete(mainOf(change.room));
      break;
    case "setPlayback":
      emit({ type: "accountData", name: "playback", value: { volume: change.volume, muted: change.muted } });
      return;
    case "setBottomBar":
      emit({ type: "accountData", name: "bottom_bar", value: { views: change.views } });
      return;
    case "addThemes":
      syncedThemes = [...syncedThemes.map((t) => change.themes.find((n) => n.name === t.name) ?? t), ...change.themes.filter((n) => !syncedThemes.some((t) => t.name === n.name))];
      emit({ type: "accountData", name: "themes", value: { themes: syncedThemes } });
      return;
    case "removeTheme":
      syncedThemes = syncedThemes.filter((t) => t.name !== change.name);
      emit({ type: "accountData", name: "themes", value: { themes: syncedThemes } });
      return;
    default:
      return;
  }
  emitFolders();
  emitChatList();
}

/** What the core would hold for send later (in memory). */
let scheduledMessages: ScheduledMessage[] = [
  { id: "s1", roomId: roomId(0), body: "Happy birthday!", at: now + 5 * HOUR, replyTo: null, delayId: "d1" },
];
const emitScheduled = () => emit({ type: "sendLater", scheduled: scheduledMessages });

let generation = 0;
/** The open chat's main room, and where its new messages go (a merged chat). */
let openMain: string | null = null;
let sendTo: string | null = null;
const roomRow = (id: string) => rooms.find((r) => r.roomId === id);
const sendViaOptions = (main: string): SendViaOption[] =>
  chatRooms(main).map((id) => ({ roomId: id, network: roomRow(id)?.network ?? null, name: chatNames.get(id) ?? roomRow(id)?.name ?? id }));
const emitSendVia = (gen: number) => {
  if (openMain && merges.has(openMain)) emit({ type: "sendVia", roomId: openMain, generation: gen, options: sendViaOptions(openMain), selected: sendTo ?? openMain, latestIncoming: openMain });
};
/** The open thread's generation and messages in the fake core. */
let threadGeneration = 0;
let threadEntries: TimelineEntry[] = [];
let nsfw = false;
const pinnedIds = new Set<string>(["$e4"]);
const roomExtras = new Map<string, { name: string | null; topic: string | null; notifications: NotificationMode }>();
const extras = (id: string) => {
  if (!roomExtras.has(id)) roomExtras.set(id, { name: null, topic: "Climbing on Saturdays. Bring snacks.", notifications: "default" });
  return roomExtras.get(id)!;
};
const mockMembers: MemberInfo[] = [
  { userId: "@test:example.com", name: "Test", avatar: null, role: "admin", powerLevel: 100, bridgeBot: false, invited: false },
  { userId: "@ana:example.com", name: "Ana Souza", avatar: null, role: "moderator", powerLevel: 50, bridgeBot: false, invited: false },
  { userId: "@ben:example.com", name: "Ben Carter", avatar: null, role: "member", powerLevel: 0, bridgeBot: false, invited: false },
  { userId: "@priya:example.com", name: "Priya", avatar: null, role: "member", powerLevel: 0, bridgeBot: false, invited: true },
  { userId: "@whatsappbot:example.com", name: "WhatsApp bridge bot", avatar: null, role: "admin", powerLevel: 100, bridgeBot: true, invited: false },
];
let timeline: TimelineEntry[] = [];

type Ev = Extract<TimelineEntry, { kind: "event" }>;

const button = (text: string, type: "url" | "callback" | "copy" | "text" | "other", over: Partial<{ url: string; data: string; copy: string }> = {}) => ({
  text,
  type,
  url: over.url ?? null,
  data: over.data ?? null,
  copy: over.copy ?? null,
});

const MOCK_COMMENTERS = [
  { id: "user:101", name: "Ana" },
  { id: "user:102", name: "Ben" },
  { id: "channel:7", name: "Daily News" },
];

/** The mock post's comments (the server's `/comments`), oldest first; comments written in the dev harness are added. */
const mockComments: TgComment[] = [
  comment(1, "Ana", "Where's the link?", 50, { senderPeer: "user:101", reactions: [["👍", 3]], chosen: ["👍"], link: "tg://privatepost?channel=5&post=5&comment=1" }),
  comment(2, "Daily News", "Here it is", 40, { senderPeer: "channel:7", replyTo: 1, links: [["Here it is", "https://example.org/story"]] }),
  comment(3, "Ben", "", 30, { senderPeer: "user:102", media: "photo", hasThumb: true, mime: "image/jpeg", size: 240_000, fileName: "view.jpg", reactions: [["🔥", 2], ["❤", 1]], link: "tg://privatepost?channel=5&post=5&comment=3" }),
  comment(4, "Ana", "Listen to this", 20, { senderPeer: "user:101", media: "voice", duration: 14, mime: "audio/ogg", size: 52_000, fileName: "voice.ogg", replyTo: 3 }),
  comment(5, "Ben", "Notes from the route", 10, { senderPeer: "user:102", media: "file", mime: "application/pdf", size: 2_400_000, fileName: "route-notes.pdf" }),
  comment(6, "Cleo", "Thanks, all", 5, { senderPeer: "user:103", replyTo: 2 }),
];

function comment(id: number, sender: string, text: string, minutesAgo: number, over: Partial<TgComment> = {}): TgComment {
  return {
    id,
    sender,
    text,
    timestamp: now - minutesAgo * 60 * 1000,
    links: [],
    media: null,
    link: null,
    senderPeer: null,
    replyTo: null,
    hasThumb: false,
    reactions: [],
    duration: null,
    mime: null,
    size: null,
    fileName: null,
    chosen: [],
    ...over,
  };
}

/** Adds one of the user's comments to the mock post. */
function addOwnComment(over: Partial<TgComment>): void {
  mockComments.push(comment(Math.max(...mockComments.map((c) => c.id)) + 1, "Test", "", 0, { senderPeer: "user:1", ...over }));
}

/** Adds what only some networks have to the mock chat: a Telegram bot with buttons, an album and a notice that opens in
 * Telegram; a WhatsApp poll. Returns the Telegram extras the server would send. */
function addNetworkFixtures(network: Network | null): Record<string, TgExtras> {
  if (network === "whatsapp") {
    const body = "Lunch?\n1. Pizza\n2. Sushi\nThis message is a poll. Please open WhatsApp to vote.";
    timeline.push(message(30, false, body, 40, { content: { type: "text", body, html: null } }));
    return {};
  }
  if (network !== "telegram") return {};
  const ghost = "@telegram_55:example.com";
  const photo = (i: number, secondsAgo: number): Ev =>
    message(i, false, "Photo", 0, {
      id: `tg${i}`,
      eventId: `$tg${i}`,
      sender: ghost,
      senderName: "Daily News",
      timestamp: now - 30 * 60 * 1000 + secondsAgo * 1000,
      content: { type: "image", media: media(`album${i}`, "image/jpeg", 200_000), thumbnail: null, width: 1200, height: 800, caption: i === 3 ? "Photos from the harbour" : null, captionHtml: null, filename: `harbour${i}.jpg` },
    });
  timeline.push(
    message(20, false, "Pick a topic", 33, {
      id: "tg1",
      eventId: "$tg1",
      sender: ghost,
      senderName: "Daily News",
      content: { type: "text", body: "Pick a topic", html: null },
    }),
    photo(2, 0),
    photo(3, 1),
    photo(4, 2),
    message(21, false, "Too large file harbour.mp4 (80 MiB)", 20, {
      id: "tg5",
      eventId: "$tg5",
      sender: ghost,
      senderName: "Daily News",
      content: { type: "notice", body: "Too large file harbour.mp4 (80 MiB)", html: null },
    }),
  );
  // The album's photos take their events from the ids above: tg2 to tg4. Reactions of a channel come only from Telegram.
  const album = "9001";
  return {
    $tg1: {
      album: null,
      link: "tg://openmessage?user_id=1&message_id=1",
      reactions: [["👍", 12], ["❤", 3]],
      buttons: [
        [button("Site", "url", { url: "https://example.org" }), button("Copy code", "copy", { copy: "ABC-123" })],
        [button("Yes", "callback", { data: "eWVz" }), button("Alert", "callback", { data: "YWxlcnQ=" })],
        [button("Menu", "text"), button("Buy", "other")],
      ],
    },
    $tg2: { album, buttons: [], link: "tg://openmessage?user_id=1&message_id=2", reactions: [] },
    $tg3: { album, buttons: [], link: "tg://openmessage?user_id=1&message_id=3", reactions: [["🔥", 7]] },
    $tg4: { album, buttons: [], link: "tg://openmessage?user_id=1&message_id=4", reactions: [] },
    $tg5: { album: null, buttons: [], link: "tg://openmessage?user_id=1&message_id=5", reactions: [], comments: 6, commenters: MOCK_COMMENTERS, commentsUnread: true },
  };
}

function message(i: number, own: boolean, text: string, minutesAgo: number, over: Partial<Ev> = {}): Ev {
  return {
    kind: "event",
    id: `m${i}`,
    eventId: `$e${i}`,
    sender: own ? "@test:example.com" : "@ana:example.com",
    senderName: own ? "Test" : "Ana Souza",
    senderAvatar: null,
    own,
    timestamp: now - minutesAgo * 60 * 1000,
    content: { type: "text", body: text, html: null },
    summary: text,
    replyTo: null,
    reactions: [],
    threadReplies: 0,
    inThread: false,
    sendState: own ? "sent" : null,
    edited: i === 4,
    readBy: [],
    roomId: null,
    network: null,
    highlighted: false,
    onlyEmoji: false,
    deleted: false,
    reel: null,
    call: null,
    shield: null,
    ...over,
  };
}

const media = (key: string, mime: string, size: number) => ({ key: `mock/${key}`, encrypted: false, mime, size });

/** Applies `change` to the mock timeline's message `id` and sends the diff. */
function changeMessage(gen: number, id: string, change: (e: Ev) => Ev | null) {
  const index = timeline.findIndex((e) => e.kind === "event" && e.id === id);
  if (index < 0) throw "That message is no longer in the chat";
  const next = change(timeline[index] as Ev);
  if (next) {
    timeline[index] = next;
    emit({ type: "timeline", roomId: "", generation: gen, diffs: [{ op: "set", index, value: next }] });
  } else {
    timeline.splice(index, 1);
    emit({ type: "timeline", roomId: "", generation: gen, diffs: [{ op: "remove", index }] });
  }
}

function pushOwn(gen: number, over: Partial<Ev>) {
  const room = sendTo ?? openMain;
  const merged = !!openMain && merges.has(openMain);
  const value = { ...message(100 + timeline.length, true, over.summary ?? "", 0, { roomId: room, network: merged && room ? (roomRow(room)?.network ?? null) : null, ...over }), id: `local${timeline.length}`, eventId: `$local${timeline.length}` };
  timeline.push(value);
  emit({ type: "timeline", roomId: "", generation: gen, diffs: [{ op: "pushBack", value }] });
}

const desktop: DesktopSettings = {
  notifications: true,
  messagePreviews: true,
  closeToTray: true,
  taskbarCount: true,
  menuBarCount: true,
  clipboardSync: false,
  clipboardSend: true,
  clipboardReceive: true,
  clipboardAutoCopy: true,
  clipboardMedia: true,
  clipboardImages: true,
  clipboardFiles: true,
  clipboardMaxMb: 20,
  clipboardDownloadDir: null,
  callRelay: true,
  linkPreviews: true,
  startWithComputer: true,
  canStartWithComputer: true,
  sounds: {},
  hasTray: true,
  theme: "system",
  mica: false,
  vibrancy: false,
};
let mockAppearance: Appearance = { ...DEFAULT_APPEARANCE };
let mockThemes: LibraryTheme[] = [];
const mockTranslation: TranslationInfo = { rooms: [], outgoing: {}, offerDismissed: [], target: null, targetLanguage: "en", hasGeminiKey: false };

// The login window: WhatsApp has flows (QR, then logged in after a few seconds), Telegram a phone number form.
let mockLogin: { network: Network; timer?: ReturnType<typeof setTimeout> } | null = null;
const loginEmit = (content: LoginContent) => mockLogin && emit({ type: "networkLogin", network: mockLogin.network, content });
const QR_STEP = {
  type: "displayAndWait" as const,
  loginId: "l1",
  stepId: "qr",
  instructions: "Open WhatsApp on your phone, then Linked devices → Link a device.",
  kind: "qr" as const,
  data: "2@mock-whatsapp-login-code,abcdefghijklmnop",
  imageUrl: null,
  canCancel: true,
};
const PHONE_STEP = {
  type: "userInput" as const,
  loginId: "l2",
  stepId: "phone",
  instructions: "Enter your phone number, with the country code.",
  fields: [
    { type: "phoneNumber" as const, id: "phone", name: "Phone number", description: "Like +61 412 345 678", defaultValue: "", optional: false, pattern: "^\\+\\d[\\d ]+$", options: [] },
  ],
};

const webHandlers = new Set<(event: WebLoginEvent) => void>();
export function onMockLoginWeb(handler: (event: WebLoginEvent) => void) {
  webHandlers.add(handler);
  return () => webHandlers.delete(handler);
}
const webEmit = (event: WebLoginEvent) => webHandlers.forEach((h) => h(event));
const COOKIES_STEP = {
  type: "cookies" as const,
  loginId: "l1",
  stepId: "cookies",
  instructions: "",
  url: "https://www.linkedin.com/login",
  hidden: false,
};

const MOCK_CONTACTS: BridgeContact[] = [
  { id: "1", name: "Ann Lee", avatarUrl: null, identifiers: ["+61400111222"], mxid: null, dmRoomMxid: null },
  { id: "2", name: "Bob Stone", avatarUrl: null, identifiers: ["+61400333444"], mxid: null, dmRoomMxid: "!bob:omnia.test" },
];

export const mockCore = {
  // Google Messages is left out, to show its Google sign-in.
  loginNetworks: async () => Object.keys(NETWORKS).filter((n) => n !== "gmessages"),
  refreshLoginNetworks: async () => Object.keys(NETWORKS).filter((n) => n !== "gmessages"),
  networkAccounts: async (network: Network) => {
    const h = status.networks[network];
    if (!h || h.state === "notLoggedIn") return [];
    return [{ id: `${network}-1`, name: h.account ?? NETWORKS[network].name, detail: null, state: h.state, message: h.message }];
  },
  openLoginWeb: async (kind: WebLoginKind) => {
    webEmit({ state: "open", kind, ready: false });
    setTimeout(() => {
      if (kind === "cookies") webEmit({ state: "open", kind, ready: true });
      else if (kind === "discord") loginEmit({ kind: "complete", instructions: "" });
      else webEmit({ state: "googleSent", roomId: rooms[0]?.id ?? "" });
    }, 4000);
  },
  loginWebDone: async () => {
    loginEmit({ kind: "cookies", step: COOKIES_STEP, submitting: true, error: null, viaServer: false, viewUrl: null });
    setTimeout(() => loginEmit({ kind: "complete", instructions: "" }), 1500);
  },
  closeLoginWeb: async () => {},
  searchChats: async (query: string) => {
    const q = query.toLowerCase();
    return rooms.filter((r) => r.name.toLowerCase().includes(q));
  },
  searchMessages: async (query: string, inRooms: string[] | null): Promise<SearchPage> => {
    await new Promise((r) => setTimeout(r, 300));
    const q = query.toLowerCase();
    const results: MessageResult[] = [];
    for (const room of rooms) {
      if (inRooms && !inRooms.includes(room.roomId)) continue;
      const text = room.preview?.text ?? "";
      if (!text.toLowerCase().includes(q)) continue;
      results.push({
        chatRoomId: room.roomId,
        roomId: room.roomId,
        eventId: `$preview-${room.roomId}`,
        chatName: room.name,
        chatAvatar: room.avatar,
        network: room.network,
        isDm: room.isDm,
        senderName: room.preview?.sender ?? "",
        own: room.preview?.own ?? false,
        body: text,
        timestamp: room.latestMessage ?? Date.now(),
      });
    }
    return { search: 1, results, end: true };
  },
  searchMore: async (search: number): Promise<SearchPage> => ({ search, results: [], end: true }),
  logOutOfNetwork: async () => {},
  logOutOfAccount: async () => {},
  openNetworkLogin: async (network: Network) => {
    mockLogin = { network };
    if (network === "discord") return loginEmit({ kind: "discordChoice" });
    if (network === "linkedin") {
      return loginEmit({ kind: "cookies", step: COOKIES_STEP, submitting: false, error: null, viaServer: false, viewUrl: null });
    }
    if (network === "telegram") return loginEmit({ kind: "input", step: PHONE_STEP, submitting: false, error: null });
    loginEmit({
      kind: "flows",
      flows: [
        { id: "qr", name: "QR code", description: "Scan a QR code with WhatsApp on your phone" },
        { id: "phone", name: "Pairing code", description: "Type a code into WhatsApp on your phone" },
      ],
      recommended: "qr",
    });
  },
  networkLoginEvent: async (event: LoginEvent) => {
    if (!mockLogin) return;
    switch (event.type) {
      case "selectFlow":
        loginEmit({ kind: "display", step: QR_STEP, cancelling: false });
        mockLogin.timer = setTimeout(() => loginEmit({ kind: "complete", instructions: "" }), 8000);
        break;
      case "submitInput":
        loginEmit({ kind: "input", step: PHONE_STEP, submitting: false, error: "That phone number isn't on Telegram." });
        break;
      case "cancelDisplay":
        clearTimeout(mockLogin.timer);
        void mockCore.openNetworkLogin(mockLogin.network);
        break;
      case "tryAgain":
        void mockCore.openNetworkLogin(mockLogin.network);
        break;
      case "discordWeb":
        loginEmit({ kind: "discordWeb", submitting: false });
        break;
      case "discordPaste":
        loginEmit({ kind: "discordToken", submitting: false, error: null });
        break;
      case "discordToken":
        loginEmit({ kind: "complete", instructions: "" });
        break;
      default:
        break;
    }
  },
  closeNetworkLogin: async () => {
    clearTimeout(mockLogin?.timer);
    mockLogin = null;
  },
  openBridgeChat: async (_network: Network, _login: boolean) => rooms[0]?.id ?? "",
  // A stand-in picture: the real one is drawn by the core.
  qrSvg: async (_data: string) =>
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 21 21" shape-rendering="crispEdges"><rect width="21" height="21" fill="#fff"/><path d="M1 1h7v7H1zM13 1h7v7h-7zM1 13h7v7H1z" fill="none" stroke="#000" stroke-width="1"/><path d="M3 3h3v3H3zM15 3h3v3h-3zM3 15h3v3H3zM10 2h1v1h-1zM10 5h2v2h-2zM12 10h3v1h-3zM10 12h1v3h-1zM14 14h3v3h-3zM18 12h1v2h-1zM12 18h2v1h-2z" fill="#000"/></svg>',
  whatsappStories: async () => [],
  notificationDefaults: async () => ({ oneToOne: "all" as const, group: "mentions" as const, muted: [] }),
  setDefaultNotificationMode: async () => {},
  myProfile: async () => ({ displayName: "Alex", avatar: null }),
  setMyAvatar: async () => "mxc://mock/avatar",
  appInfo: async () => ({ version: "0.0.0-mock", source: "https://github.com/orvoss/omnia-windows", homeserver: "mock" }),
  restoreSession: async () => {
    emit({ type: "sync", state: "running" });
    emit({ type: "verification", state: "unverified" });
    emitFolders();
    emit({ type: "accountData", name: "status", value: status });
    emitChatList();
    emit({ type: "roomListLoading", loaded: true, total: rooms.length });
    return "@test:example.com";
  },
  login: async () => "@test:example.com",
  logout: async () => {},
  recover: async (key: string) => {
    if (key.trim().length < 10) throw "That recovery key isn't right.";
    emit({ type: "verification", state: "verified" });
  },
  resendChatList: async () => emitChatList(),
  resendState: async () => {
    emitScheduled();
    emitAds();
    emitFolders();
    emitChatList();
  },
  setChatListView: async (view: View, network: Network | null, filters: ListFilter[], folder: string | null) => {
    selection = { view, network, filters, folder };
    emitChatList();
  },
  changeSettings: async (change: SettingsChange) => changeSettings(change),
  setPinned: async (ids: string[], pinned: boolean) => {
    rooms.forEach((r) => ids.includes(r.roomId) && (r.pinned = pinned));
    emitChatList();
  },
  setLowPriority: async (ids: string[], lowPriority: boolean) => {
    rooms.forEach((r) => ids.includes(r.roomId) && (r.lowPriority = lowPriority));
    emitChatList();
  },
  setRead: async (ids: string[], read: boolean) => {
    rooms.forEach((r) => {
      if (!ids.includes(r.roomId)) return;
      if (read) Object.assign(r, { unread: 0, mentions: 0, notifications: 0, markedUnread: false });
      else if (r.roomId === ids[0]) r.markedUnread = true;
    });
    emitChatList();
  },
  setMuted: async (ids: string[], muted: boolean, duration?: MuteDuration) => {
    rooms.forEach((r) => ids.includes(r.roomId) && (r.muted = muted));
    const length = ({ oneHour: HOUR, eightHours: 8 * HOUR, oneWeek: 7 * 24 * HOUR } as Partial<Record<MuteDuration, number>>)[duration ?? "always"];
    for (const id of ids) {
      if (muted && length) mutedUntil.set(id, Date.now() + length);
      else mutedUntil.delete(id);
    }
    emit({ type: "accountData", name: "muted_until", value: { rooms: Object.fromEntries(mutedUntil) } });
    emitChatList();
  },
  /** Pretends the second chat's people are typing in whichever of the first chats are watched. */
  watchTyping: async (watched: string[]) => {
    const demo: Record<string, string[]> = { [roomId(2)]: ["Sam"], [roomId(4)]: ["Ben", "Cy"] };
    emit({ type: "listTyping", typing: Object.fromEntries(Object.entries(demo).filter(([room]) => watched.includes(room))) });
  },
  reportChat: async () => {},
  leave: async (ids: string[]) => {
    for (const id of ids) {
      const at = rooms.findIndex((r) => r.roomId === id);
      if (at >= 0) rooms.splice(at, 1);
    }
    emitChatList();
  },
  join: async (id: string) => {
    rooms.forEach((r) => r.roomId === id && (r.invited = false));
    emitChatList();
  },
  uploadPicture: async (bytes: Uint8Array) => {
    if (bytes.length > 10 * 1024 * 1024) throw "That picture is too big (the most is 10 MB)";
    return `mxc://example.com/mock${Date.now()}`;
  },
  /** The person whose chats include `room`, in any view (the chat header's network tabs). */
  personOf: async (room: string) => {
    const people = peopleOf(collapse(rooms.map((r) => ({ ...r, name: chatNames.get(r.roomId) ?? r.name })).filter((r) => r.isDm && !r.invited && !hidden.has(r.roomId))));
    return people.find((p) => p.person?.chats.some((c) => c.roomIds.includes(room)))?.person ?? null;
  },
  everyChat: async () =>
    rooms
      .filter((r) => !r.invited && !hidden.has(r.roomId))
      .map((r) => ({ ...r, name: chatNames.get(r.roomId) ?? r.name }))
      .sort((a, b) => (b.latestMessage ?? 0) - (a.latestMessage ?? 0)),
  openRoom: async (roomId: string) => {
    generation += 1;
    timeline = [
      { kind: "timelineStart", id: "start" },
      { kind: "dayDivider", id: "d1", timestamp: now - 26 * 60 * 60 * 1000 },
      message(1, false, "Hey! Are you coming on Saturday?", 26 * 60),
      message(2, false, "We're meeting at the gym first", 26 * 60 - 1),
      message(3, true, "Yes! What time?", 25 * 60, { delivery: "failed" }),
      { kind: "dayDivider", id: "d2", timestamp: now - 60 * 60 * 1000 },
      message(4, false, "Around 10. Bring the rope please", 60, {
        content: { type: "text", body: "Around 10. Bring the rope **please**", html: "Around 10. Bring the rope <strong>please</strong>" },
        reactions: [{ key: "👍", count: 2, own: true, senders: ["Test", "Ben"] }],
      }),
      message(5, true, "The script", 59, {
        content: {
          type: "text",
          body: "```python\ndef grade(route):\n    return route.get(\"grade\", 5)  # default\n```",
          html: '<pre><code class="language-python">def grade(route):\n    return route.get(&quot;grade&quot;, 5)  # default\n</code></pre>',
        },
      }),
      message(6, false, "Photo", 59, {
        content: { type: "image", media: media("photo", "image/jpeg", 240_000), thumbnail: null, width: 1200, height: 900, caption: "The wall at the gym", captionHtml: null, filename: "wall.jpg" },
      }),
      message(7, false, "Voice message", 58, {
        content: { type: "audio", media: media("voice", "audio/ogg", 30_000), durationMs: 14_000, voice: true, waveform: Array.from({ length: 60 }, (_, i) => Math.round(512 + 400 * Math.sin(i / 3))), caption: null, filename: "voice.ogg" },
      }),
      message(8, false, "Where do we park?", 57, {
        content: { type: "poll", question: "Where do we park?", disclosed: true, maxSelections: 1, answers: [{ id: "a", text: "Out the front", votes: 1, own: false }, { id: "b", text: "Round the back", votes: 2, own: true }], ended: false, totalVotes: 3 },
      }),
      message(9, false, "File: route.pdf", 56, {
        content: { type: "file", media: media("route", "application/pdf", 1_400_000), caption: null, captionHtml: null, filename: "route.pdf" },
      }),
      // Deleted by the sender, drawn from the copy omnia kept.
      message(10, false, "Don't park at the front, it is closed", 55, { deleted: true }),
      // A reel the bridge only sent the preview of: asked for when shown, and the video replaces it.
      message(11, false, "Photo", 54, {
        content: { type: "image", media: media("reel", "image/jpeg", 80_000), thumbnail: null, width: 720, height: 1280, caption: "https://www.instagram.com/reel/Deuz27hhTDV/", captionHtml: null, filename: "reel.jpg" },
        reel: { url: "https://www.instagram.com/reel/Deuz27hhTDV/", unresolved: true, hideCaption: true },
      }),
      // A Messenger call, from omnia-server's patched Meta bridge.
      message(32, false, "Missed video call · 17:11", 53, {
        content: { type: "notice", body: "Missed video call · 17:11", html: null },
        call: { video: true, missed: true, group: false, ongoing: false, title: "Missed video call", subtitle: "17:11", callBack: "https://www.messenger.com/", own: false },
      }),
      message(12, false, "Location", 53, { content: { type: "location", body: "Location: The gym", geoUri: "geo:-33.8688,151.2093" } }),
      message(13, false, "Ask @Ben Hall about the car", 52, {
        content: { type: "text", body: "Ask Ben Hall about the car", html: 'Ask <a href="https://matrix.to/#/@ben:example.com">Ben Hall</a> about the car' },
        shield: { red: false, code: "unverifiedIdentity" },
      }),
      { kind: "readMarker", id: "rm" },
      message(5, true, "Will do 👍 see https://example.org/route", 2, {
        replyTo: { eventId: "$e4", senderName: "Ana Souza", text: "Around 10. Bring the rope please", own: false },
        readBy: [{ userId: "@ana:example.com", name: "Ana Souza", avatar: null }],
      }),
      // The bridge handed this one to its network, and nobody has read it yet: the filled check.
      message(34, true, "On my way", 1, { delivery: "delivered" }),
    ];
    const extras = addNetworkFixtures(rooms.find((r) => r.roomId === roomId)?.network ?? null);
    // Every message knows its room; in a merged chat the messages alternate between its rooms.
    openMain = mainOf(roomId);
    sendTo = openMain;
    const inChat = chatRooms(openMain);
    const mergedChat = inChat.length > 1;
    let n = 0;
    timeline = timeline.map((e) => {
      if (e.kind !== "event") return e;
      const room = inChat[n++ % inChat.length];
      return { ...e, roomId: room, network: mergedChat ? (roomRow(room)?.network ?? null) : null };
    });
    emit({ type: "timeline", roomId, generation, diffs: [{ op: "reset", values: timeline }] });
    emitSendVia(generation);
    if (Object.keys(extras).length > 0) emit({ type: "telegramExtras", roomId, generation, messages: extras });
    return generation;
  },
  closeRoom: async () => {},
  selectSendRoom: async (gen: number, room: string) => {
    if (!openMain || !chatRooms(openMain).includes(room)) throw "That room isn't in this chat.";
    sendTo = room;
    emitSendVia(gen);
  },
  mergeReview: async (skipped: string[]): Promise<MergeGroup[]> => {
    // Chats with the same first name on different networks, one chat per network.
    const byName = new Map<string, ChatRow[]>();
    for (const r of collapse(rooms.filter((x) => !x.invited && !hidden.has(x.roomId)))) {
      const key = r.name.toLowerCase().split(" ")[0];
      byName.set(key, [...(byName.get(key) ?? []), r]);
    }
    return [...byName.values()]
      .map((chats) => chats.filter((c, i) => chats.findIndex((o) => o.network === c.network) === i))
      .filter((chats) => chats.length >= 2)
      .map((chats) => ({
        key: chats.flatMap((c) => chatRooms(mainOf(c.roomId))).sort().join(","),
        chats: chats.map((room) => ({ room, roomIds: chatRooms(mainOf(room.roomId)), networks: room.network ? [room.network] : [], latestMessage: room.latestMessage })),
      }))
      .filter((g) => !skipped.includes(g.key));
  },
  mergeCandidates: async (room: string, query: string): Promise<MergeCandidates> => {
    const main = mainOf(room);
    const inChat = chatRooms(main);
    const q = query.trim().toLowerCase();
    const named = (r: ChatRow) => ({ ...r, name: chatNames.get(r.roomId) ?? r.name });
    const own = inChat.flatMap((id) => rooms.filter((r) => r.roomId === id).map(named));
    const firstName = (own[0]?.name ?? "").split(" ")[0].toLowerCase();
    const rest = collapse(rooms.filter((r) => !r.invited && !hidden.has(r.roomId)).map(named))
      .filter((r) => !inChat.includes(r.roomId) && r.name.toLowerCase().includes(q))
      .sort((a, b) => (b.latestMessage ?? 0) - (a.latestMessage ?? 0));
    const same = (r: ChatRow) => firstName !== "" && r.name.toLowerCase().split(" ")[0] === firstName;
    return { rooms: own.filter((r) => r.name.toLowerCase().includes(q) || q === ""), suggestions: rest.filter(same), others: rest.filter((r) => !same(r)) };
  },
  openRoomAt: async (roomId: string, _eventId: string) => mockCore.openRoom(roomId),
  paginateForward: async () => true,
  resolveReel: async (gen: number, id: string) => {
    // The bridge's edit turns the preview into the video a moment later.
    setTimeout(() => changeMessage(gen, id, (e) => (e.content.type === "image" ? { ...e, content: { ...e.content, type: "video", durationMs: 15_000, media: e.content.media }, reel: e.reel && { ...e.reel, unresolved: false } } as Ev : e)), 1500);
  },
  resolveLink: async (url: string): Promise<LinkTarget> => {
    const user = url.match(/^https:\/\/matrix\.to\/#\/(@[^/?]+)/);
    if (user) return { kind: "user", userId: decodeURIComponent(user[1]) };
    const room = url.match(/^https:\/\/matrix\.to\/#\/(![^/?]+)(?:\/(\$[^?]+))?/);
    if (room) return { kind: "room", roomId: decodeURIComponent(room[1]), eventId: room[2] ? decodeURIComponent(room[2]) : null, joined: true };
    return { kind: "other" };
  },
  linkPreview: async (url: string): Promise<LinkPreview | null> =>
    url.includes("example.org") ? { url, title: "Climbing route", description: "The route up the wall, with the holds marked.", siteName: "example.org", image: null, imageWidth: null, imageHeight: null } : null,
  forwardMessage: async () => {},
  reportMessage: async () => {},
  pressTelegramButton: async (_gen: number, _eventId: string, data: string): Promise<PressAnswer> =>
    data === "YWxlcnQ=" ? { message: "This is a bot's alert.", alert: true, url: null } : { message: "Done. The bot answered.", alert: false, url: null },
  telegramLink: async (_room: string, eventId: string) => `tg://openmessage?user_id=1&message_id=${eventId.length}`,
  resolveTelegramLink: async (_url: string) => ({ room: null, eventId: null }),
  topMessages: async (rooms: string[], since: number | null): Promise<TgTop> => ({
    telegramRooms: rooms,
    messages: ([
      { room: rooms[0], telegramId: 41, eventId: "$tg3", sender: "Daily News", link: "tg://privatepost?channel=5&post=41", text: "Photos from the harbour", hasMedia: true, timestamp: now - 3 * HOUR, reactions: [["👍", 120], ["❤", 31]], total: 151 },
      { room: rooms[0], telegramId: 12, eventId: null, sender: "Daily News", link: "tg://privatepost?channel=5&post=12", text: "An older post the bridge never imported", hasMedia: false, timestamp: now - 20 * 24 * HOUR, reactions: [["🔥", 40]], total: 40 },
    ] as TgTop["messages"]).filter((m) => since === null || m.timestamp >= since),
  }),
  whatsappLink: async () => "https://wa.me/61400000000",
  paginateUntil: async () => ({ done: true, atStart: true }),
  paginateBack: async (gen: number) => {
    emit({ type: "paginating", roomId: "", generation: gen, running: false, atStart: true });
  },
  sendText: async (gen: number, body: string, replyTo: string | null = null) => {
    if (gen === threadGeneration) {
      const value = { ...message(200 + threadEntries.length, true, body, 0), id: `t${threadEntries.length}`, eventId: `$t${threadEntries.length}`, inThread: true };
      threadEntries.push(value);
      emit({ type: "thread", roomId: "", rootEventId: "", generation: gen, diffs: [{ op: "pushBack", value }] });
      return;
    }
    const original = timeline.find((e) => e.kind === "event" && e.eventId === replyTo) as Ev | undefined;
    pushOwn(gen, {
      content: { type: "text", body, html: null },
      summary: body,
      replyTo: original ? { eventId: original.eventId!, senderName: original.senderName, text: original.summary, own: original.own } : null,
    });
  },
  roomMembers: async (_gen: number) => ({
    members: [
      { userId: "@ana:example.com", name: "Ana Souza", avatar: null },
      { userId: "@ben:example.com", name: "Ben Hall", avatar: null },
      { userId: "@joanna:example.com", name: "Joanna Kim", avatar: null },
    ],
    canMentionRoom: true,
  }),
  composerInfo: async (_gen: number) => {
    const network = (sendTo && roomRow(sendTo)?.network) || "whatsapp";
    return { features: { maxTextLength: network === "signal" ? 120 : 500, textingProtocol: network === "gmessages" ? "rcs" : null }, network, networkName: NETWORKS[network].name };
  },
  sendVoice: async (gen: number, voice: { bytes: Uint8Array; mime: string; durationMs: number; waveform: number[] }) => {
    pushOwn(gen, {
      content: {
        type: "audio",
        media: media("voice-message.ogg", voice.mime, voice.bytes.length),
        durationMs: voice.durationMs,
        voice: true,
        waveform: voice.waveform.map((v) => Math.round(v * 1023)),
        caption: null,
        filename: "voice-message.ogg",
      },
      summary: "Voice message",
    });
  },
  sendFile: async (gen: number, bytes: Uint8Array, filename: string, caption: string | null) => {
    pushOwn(gen, {
      content: { type: "file", media: media(filename, "application/octet-stream", bytes.length), caption, captionHtml: null, filename },
      summary: caption ?? `File: ${filename}`,
    });
  },
  gifStatus: async () => ({ configured: true, builtIn: true }),
  setGifKey: async (key: string | null) => ({ configured: !!key?.trim(), builtIn: false }),
  gifSearch: async (query: string, page: number) => {
    const colours = ["#e57373", "#64b5f6", "#81c784", "#ffb74d", "#ba68c8", "#4db6ac"];
    const gifs = Array.from({ length: 12 }, (_, i) => {
      const n = (page - 1) * 12 + i;
      const [w, h] = [200, [120, 200, 260][n % 3]];
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="100%" height="100%" fill="${colours[n % colours.length]}"/><text x="50%" y="50%" font-size="28" text-anchor="middle" fill="white">${query || "GIF"} ${n + 1}</text></svg>`;
      const url = `data:image/svg+xml,${encodeURIComponent(svg)}`;
      return { id: String(n), title: `${query || "trending"} ${n + 1}`, preview: url, send: url, width: w, height: h, placeholder: null };
    });
    return { gifs, hasNext: page < 3 };
  },
  sendGif: async (gen: number, _url: string, title: string) => {
    pushOwn(gen, {
      content: { type: "file", media: media(`${title}.gif`, "image/gif", 1), caption: null, captionHtml: null, filename: `${title}.gif` },
      summary: "GIF",
    });
  },
  clipboardText: async () => null,
  editMessage: async (gen: number, id: string, body: string) =>
    changeMessage(gen, id, (e) => ({ ...e, content: { type: "text", body, html: null }, summary: body, edited: true })),
  removeMessage: async (gen: number, id: string) =>
    changeMessage(gen, id, (e) => ({ ...e, content: { type: "deleted" }, summary: "Message deleted", reactions: [] })),
  toggleReaction: async (gen: number, id: string, key: string) =>
    changeMessage(gen, id, (e) => {
      const existing = e.reactions.find((r) => r.key === key);
      let reactions = e.reactions.filter((r) => r.key !== key);
      if (!existing) reactions = [...reactions, { key, count: 1, own: true, senders: ["Test"] }];
      else if (!existing.own) reactions = e.reactions.map((r) => (r.key === key ? { ...r, count: r.count + 1, own: true, senders: [...r.senders, "Test"] } : r));
      else if (existing.count > 1) reactions = e.reactions.map((r) => (r.key === key ? { ...r, count: r.count - 1, own: false, senders: r.senders.filter((s) => s !== "Test") } : r));
      return { ...e, reactions };
    }),
  vote: async (gen: number, id: string, answers: string[]) =>
    changeMessage(gen, id, (e) => {
      if (e.content.type !== "poll") return e;
      const list = e.content.answers.map((a) => {
        const was = a.own ? 1 : 0;
        const now = answers.includes(a.id) ? 1 : 0;
        return { ...a, own: now === 1, votes: a.votes - was + now };
      });
      return { ...e, content: { ...e.content, answers: list, totalVotes: list.reduce((n, a) => n + a.votes, 0) } };
    }),
  endPoll: async (gen: number, id: string) =>
    changeMessage(gen, id, (e) => (e.content.type === "poll" ? { ...e, content: { ...e.content, ended: true } } : e)),
  scheduleMessage: async (roomId: string, body: string, at: number, replyTo: string | null = null) => {
    if (!body.trim()) throw "Write a message to schedule";
    // Every third one is "kept by the app", as an encrypted chat's would be.
    const delayId = scheduledMessages.length % 3 === 2 ? null : `d${Date.now()}`;
    scheduledMessages = [...scheduledMessages, { id: `s${Date.now()}`, roomId, body: body.trim(), at, replyTo, delayId }].sort((a, b) => a.at - b.at);
    emitScheduled();
  },
  cancelScheduled: async (id: string) => {
    scheduledMessages = scheduledMessages.filter((m) => m.id !== id);
    emitScheduled();
  },
  sendScheduledNow: async (id: string) => {
    scheduledMessages = scheduledMessages.filter((m) => m.id !== id);
    emitScheduled();
  },
  refreshScheduled: async () => emitScheduled(),
  retrySend: async () => {},
  cancelSend: async () => {},
  messageActions: async (_gen: number, id: string) => {
    const e = timeline.find((x) => x.kind === "event" && x.id === id) as Ev | undefined;
    const live = !!e && e.content.type !== "deleted" && !e.deleted;
    return {
      reply: live,
      thread: live,
      edit: live && !!e?.own && e.content.type === "text",
      remove: live && !!e?.own,
      react: live,
      allowedReactions: null,
      copy: !!e && e.content.type === "text",
      copyLink: live,
      endPoll: live && e!.content.type === "poll",
      retry: false,
      cancel: false,
      viewSource: true,
      pin: live && !!e?.eventId && !pinnedIds.has(e.eventId),
      unpin: live && !!e?.eventId && pinnedIds.has(e.eventId),
      forward: live,
      report: live && !e?.own,
      reportAd: live && !e?.own && /^@(telegram|whatsapp|signal|instagram|meta|facebook|discord|linkedin|gmessages)_/.test(e?.sender ?? ""),
    };
  },
  spaces: async (): Promise<Space[]> => mockSpaces,
  spaceChildren: async (): Promise<SpaceChild[]> => [
    { roomId: rooms[3].roomId, name: rooms[3].name, topic: "Saturdays at the gym", avatar: null, members: 12, isSpace: false, joined: true },
    { roomId: "!gear:example.com", name: "Gear swap", topic: null, avatar: null, members: 40, isSpace: false, joined: false },
  ],
  createSpace: async (name: string) => {
    if (!name.trim()) throw "Give the space a name";
    const id = `!space${Date.now()}:example.com`;
    mockSpaces = [...mockSpaces, { roomId: id, name, avatar: null }];
    return id;
  },
  startDeviceVerification: async () => {
    emit({ type: "deviceVerification", state: { type: "waiting" } });
    setTimeout(() => emit({ type: "deviceVerification", state: { type: "starting" } }), 1200);
    setTimeout(
      () => emit({ type: "deviceVerification", state: { type: "emojis", emojis: [["🐶", "Dog"], ["🔑", "Key"], ["🎸", "Guitar"], ["🌍", "Globe"], ["⚓", "Anchor"], ["🍕", "Pizza"], ["🚀", "Rocket"]] } }),
      2000,
    );
  },
  acceptDeviceVerification: async () => emit({ type: "deviceVerification", state: { type: "starting" } }),
  confirmEmojis: async (matching: boolean) => {
    emit({ type: "deviceVerification", state: matching ? { type: "confirmed" } : { type: "cancelled", reason: "The emoji didn't match, so this session wasn't verified." } });
    if (matching) {
      setTimeout(() => {
        emit({ type: "deviceVerification", state: { type: "done" } });
        emit({ type: "verification", state: "verified" });
      }, 800);
    }
  },
  cancelDeviceVerification: async () => {},
  sendBugReport: async (text: string) => {
    if (text.includes("fail")) throw "Couldn't reach omnia's server";
  },
  takeCrash: async () => (new URLSearchParams(location.search).has("crash") ? { details: "panicked at core/src/matrix/chat.rs:12:5:\nindex out of bounds\nthread: tokio-runtime-worker\n\n   0: backtrace" } : null),
  newChatNetworks: async (): Promise<NewChatNetwork[]> => [
    { network: "whatsapp", phone: true },
    { network: "telegram", phone: false },
  ],
  newChatContacts: async (): Promise<BridgeContact[]> => MOCK_CONTACTS,
  newChatPeople: async (_network: Network, query: string): Promise<BridgeContact[]> => {
    const q = query.trim().toLowerCase();
    return q ? MOCK_CONTACTS.filter((c) => (c.name ?? "").toLowerCase().includes(q)) : MOCK_CONTACTS;
  },
  startNetworkChat: async (_network: Network, _typed: string | null, contact: BridgeContact | null) =>
    contact?.dmRoomMxid ?? rooms[0]?.id ?? "",
  searchPeople: async (query: string): Promise<FoundPerson[]> => {
    const q = query.trim().toLowerCase();
    const found = mockMembers.filter((m) => !m.bridgeBot && m.userId !== "@test:example.com" && (m.name.toLowerCase().includes(q) || m.userId.includes(q)));
    const people: FoundPerson[] = found.map((m) => ({ userId: m.userId, name: m.name, avatar: m.avatar }));
    if (/^@[^:\s]+:\S+$/.test(q) && !people.some((p) => p.userId === q)) people.unshift({ userId: q, name: null, avatar: null });
    return people;
  },
  createRoom: async (name: string) => {
    if (!name.trim()) throw "Give the room a name";
    return rooms[0].roomId;
  },
  sessions: async (): Promise<Session[]> => mockSessions,
  signOutSession: async (deviceId: string, password: string) => {
    if (password !== "password") throw "That password isn't right.";
    mockSessions = mockSessions.filter((s) => s.deviceId !== deviceId);
  },
  renameSession: async (deviceId: string, name: string) => {
    mockSessions = mockSessions.map((s) => (s.deviceId === deviceId ? { ...s, name } : s));
  },
  blockedUsers: async (): Promise<BlockedUser[]> => [...mockBlocked].map((userId) => ({ userId, name: mockMembers.find((m) => m.userId === userId)?.name ?? null })),
  setBlocked: async (userId: string, blocked: boolean) => {
    if (blocked) mockBlocked.add(userId);
    else mockBlocked.delete(userId);
  },
  telegramComments: async (): Promise<TgComments> => ({
    total: mockComments.length,
    link: "tg://privatepost?channel=5&post=5&thread=5",
    comments: mockComments.map((c) => ({ ...c, reactions: [...c.reactions], chosen: [...c.chosen] })),
  }),
  // The fake core has no bridged discussion group: comments come from "the server".
  openTelegramComments: async (): Promise<TgComments> => ({
    total: mockComments.length,
    link: "tg://privatepost?channel=5&post=5&thread=5",
    comments: mockComments.map((c) => ({ ...c, reactions: [...c.reactions], chosen: [...c.chosen] })),
    live: false,
  }),
  closeTelegramComments: async () => {},
  sendTelegramComment: async (_gen: number, _room: string, _eventId: string, text: string, replyTo: number | null) => {
    if (!text.trim()) throw "Write a comment first";
    addOwnComment({ text, replyTo });
  },
  reactToTelegramComment: async (_room: string, _eventId: string, commentId: number, emoji: string | null) => {
    const c = mockComments.find((x) => x.id === commentId);
    if (!c) throw "That comment is gone";
    // The user has one reaction at a time; the counts follow.
    for (const old of c.chosen) c.reactions = c.reactions.map(([e, n]) => (e === old ? ([e, n - 1] as [string, number]) : [e, n] as [string, number])).filter(([, n]) => n > 0);
    c.chosen = [];
    if (emoji) {
      const existing = c.reactions.find(([e]) => e === emoji);
      c.reactions = existing ? c.reactions.map(([e, n]) => (e === emoji ? [e, n + 1] as [string, number] : [e, n] as [string, number])) : [...c.reactions, [emoji, 1]];
      c.chosen = [emoji];
    }
    c.reactions.sort((a, b) => b[1] - a[1]);
  },
  sendTelegramCommentFile: async (_gen: number, _room: string, _eventId: string, bytes: Uint8Array, filename: string, mime: string | null, caption: string | null, replyTo: number | null) => {
    if (bytes.length > COMMENT_UPLOAD_MAX) throw "Files over 20 MB can't be posted as comments";
    const media = mime?.startsWith("image/") ? "photo" : mime?.startsWith("video/") ? "video" : "file";
    addOwnComment({ text: caption ?? "", replyTo, media, mime, size: bytes.length, fileName: filename });
  },
  openTelegramCommentFile: async () => {},
  telegramLinkedChat: async (room: string): Promise<TgLinkedChat | null> => {
    // Telegram chats come in pairs: a channel and its discussion group.
    if (roomRow(room)?.network !== "telegram") return null;
    const group = room !== roomId(29);
    const other = group ? roomId(29) : roomId(2);
    return {
      isGroup: group,
      title: group ? "Daily News chat" : "Daily News",
      room: other,
      link: "tg://resolve?domain=daily_news_chat",
      unread: rooms.find((r) => r.roomId === other)?.notifications ?? 0,
    };
  },
  adReport: async (_gen: number, id: string): Promise<AdReport> => {
    const e = timeline.find((x) => x.kind === "event" && x.id === id) as Ev | undefined;
    const text = e && e.content.type === "text" ? e.content.body : null;
    const links = [...(text ?? "").matchAll(/(?:t\.me\/|@)([A-Za-z][A-Za-z0-9_]{3,31})/g)].map((m) => `t.me/${m[1].toLowerCase()}`);
    return { text, links: [...new Set(links)].slice(0, 5), eventId: e?.eventId ?? null };
  },
  recentlyHiddenAds: async () => mockHiddenAds,
  messageText: async (_gen: number, id: string) => {
    const e = timeline.find((x) => x.kind === "event" && x.id === id) as Ev | undefined;
    return e && e.content.type === "text" ? e.content.body : "";
  },
  makeTask: async () => {},
  takePendingLink: async () => null,
  messageSource: async (_gen: number, id: string) => JSON.stringify(timeline.find((x) => x.id === id), null, 2),
  setTyping: async () => {},
  openMediaWith: async () => {},
  copyMediaImage: async () => {},
  shareMedia: async () => {},
  quickLookMedia: async () => {},
  markRead: async () => {},
  roomDetails: async (id: string): Promise<RoomDetails> => {
    const r = rooms.find((x) => x.roomId === id);
    const x = extras(id);
    return { roomId: id, roomName: x.name ?? r?.name ?? null, topic: x.topic, avatar: null, memberCount: mockMembers.length - 1, encrypted: id.endsWith("3:example.com"), identifier: r?.network === "whatsapp" && r.isDm ? "+61400123456" : null, openIn: r?.network === "whatsapp" ? { network: "whatsapp", link: "https://wa.me/61400123456" } : null, notifications: x.notifications, canSetName: true, canSetTopic: true, canSetAvatar: true, canPin: true };
  },
  setNotificationMode: async (id: string, mode: NotificationMode) => {
    extras(id).notifications = mode;
    const r = rooms.find((x) => x.roomId === id);
    if (r) r.muted = mode === "mute";
    emitChatList();
  },
  chatMembers: async () => mockMembers,
  startDm: async (userId: string) => {
    const r = rooms.find((x) => x.isDm);
    if (!r) throw `Couldn't start a chat with ${userId}`;
    return r.roomId;
  },
  setRoomName: async (id: string, name: string) => {
    extras(id).name = name.trim() || null;
  },
  setRoomTopic: async (id: string, topic: string) => {
    extras(id).topic = topic.trim() || null;
  },
  setRoomAvatar: async () => {},
  pinEvent: async (_id: string, eventId: string, pinned: boolean) => {
    if (pinned) pinnedIds.add(eventId);
    else pinnedIds.delete(eventId);
  },
  pinnedMessages: async (roomId: string): Promise<PinnedMessage[]> =>
    timeline
      .filter((e): e is Ev => e.kind === "event" && !!e.eventId && pinnedIds.has(e.eventId))
      .map((e) => ({ roomId: e.roomId ?? roomId, eventId: e.eventId!, sender: e.sender, senderName: e.senderName, text: e.summary, timestamp: e.timestamp })),
  roomThreads: async (roomId: string): Promise<ThreadSummary[]> => [
    { roomId, rootEventId: "$e4", sender: "@ana:example.com", senderName: "Ana Souza", text: "Around 10. Bring the rope please", timestamp: now - 60 * 60 * 1000, replies: 2, latest: { senderName: "Test", text: "Will do", timestamp: now - 2 * 60 * 1000 } },
  ],
  openThread: async (_id: string, root: string) => {
    threadGeneration = ++generation;
    const rootMessage = (timeline.find((e) => e.kind === "event" && e.eventId === root) as Ev | undefined) ?? message(4, false, "Around 10", 60);
    threadEntries = [
      { ...rootMessage, id: `t-root`, threadReplies: 2 },
      message(30, true, "Will do", 30, { id: "t1", eventId: "$t1", inThread: true }),
      message(31, false, "Thanks!", 20, { id: "t2", eventId: "$t2", inThread: true }),
    ];
    emit({ type: "thread", roomId: "", rootEventId: root, generation: threadGeneration, diffs: [{ op: "reset", values: threadEntries }] });
    return threadGeneration;
  },
  closeThread: async () => {},
  paginateThread: async () => true,
  setShowHiddenMessages: async () => {},
  nsfwMode: async () => nsfw,
  setNsfwMode: async (on: boolean) => {
    nsfw = on;
    emit({ type: "nsfw", on });
  },
  translationInfo: async () => ({ ...mockTranslation }),
  checkGeminiKey: async (key: string): Promise<GeminiKeyCheck> =>
    key.trim() || mockTranslation.hasGeminiKey
      ? { kind: "works", translation: "Hello, how are you?" }
      : { kind: "failed", problem: "noKey", detail: null },
  changeTranslation: async (change: TranslationChange) => {
    const t = mockTranslation;
    if (change.type === "room") t.rooms = change.on ? [...t.rooms.filter((r) => r !== change.room), change.room] : t.rooms.filter((r) => r !== change.room);
    else if (change.type === "outgoing") {
      if (change.language) t.outgoing = { ...t.outgoing, [change.room]: change.language };
      else delete t.outgoing[change.room];
    } else if (change.type === "dismissOffer") {
      t.offerDismissed = [...t.offerDismissed, change.room];
      t.rooms = t.rooms.filter((r) => r !== change.room);
      delete t.outgoing[change.room];
    } else if (change.type === "geminiKey") t.hasGeminiKey = !!change.key;
    else if (change.type === "target") {
      t.target = change.language;
      t.targetLanguage = change.language ?? "en";
    }
    return { ...t };
  },
  // Pretend Telegram: a second per batch, everything "translated".
  translate: async (texts: string[]) => {
    await new Promise((r) => setTimeout(r, 1000));
    return { results: texts.map((text) => ({ text: `(translated) ${text}`, sourceLanguage: "es", engine: "telegram" as const })), problem: null };
  },
  detectLanguage: async () => "es",
  appearance: async () => mockAppearance,
  themes: async () => mockThemes,
  addThemes: async (themes: LibraryTheme[]) => {
    mockThemes = [...mockThemes.filter((t) => !themes.some((n) => n.name === t.name)), ...themes];
  },
  removeTheme: async (name: string) => {
    mockThemes = mockThemes.filter((t) => t.name !== name);
  },
  searchMarketplaceThemes: async () => ({ themes: [], total: 0, nextOffset: 0, hasMore: false }),
  downloadMarketplaceTheme: async () => new ArrayBuffer(0),
  setAppearance: async (appearance: Appearance) => {
    mockAppearance = { ...appearance, changedAt: Date.now() };
    emit({ type: "appearance", appearance: mockAppearance });
  },
  desktopSettings: async () => ({ ...desktop, sounds: { ...desktop.sounds } }),
  clipboardSyncStatus: async () => ({
    state: desktop.clipboardSync ? (desktop.clipboardSend || desktop.clipboardReceive ? "active" : "paused") : "off",
    summary: !desktop.clipboardSync
      ? "Clipboard Sync is off"
      : desktop.clipboardSend || desktop.clipboardReceive
        ? "Clipboard Sync active"
        : "Send Clipboard and Receive Clipboard are both off",
    lastSent: null,
    lastReceived: null,
    lastError: null,
    recent: [],
  }),
  copyRecentClipboard: async () => {},
  saveRecentClipboard: async () => "clipboard.png",
  clearRecentClipboard: async () => {},
  takePendingChat: async () => null,
  setDesktopSetting: async (change: DesktopChange) => {
    if (change.type === "theme") desktop.theme = change.theme;
    else if (change.type === "clipboardMaxMb") desktop.clipboardMaxMb = change.mb;
    else if (change.type === "clipboardDownloadDir") desktop.clipboardDownloadDir = change.path;
    else if (change.type === "sound") {
      if (change.sound === "default") delete desktop.sounds[change.key];
      else desktop.sounds[change.key] = change.sound;
    } else desktop[change.type] = change.on;
  },
  testNotification: async () => {},
  checkForUpdate: async () => null,
  installUpdate: async () => {},
};

export async function onMockEvent(handler: Handler) {
  handlers.add(handler);
  return () => handlers.delete(handler);
}

// People (the phone's unified contacts): the contact card's state and the pure parts of what it does. The matching
// that makes the list is in the core (core/src/omnia/people.rs); this holds which person's card is open and works
// out the changes the card's buttons make to the synced `contacts` (core `SettingsChange`).

import { createSignal } from "solid-js";
import { matchingChats, searchKey, type ListItem } from "./chatList";
import type { ChatRow, Network, Contact, ContactChat, SettingsChange } from "./core";
import { NETWORKS } from "./networks";
import { closePane, pane, showPane } from "./panes";

/** A room of the person whose card is open: it follows them through renames, additions and merges. */
const [anchor, setAnchor] = createSignal<string | null>(null);

export const contactAnchor = anchor;

/** Set by the right-click menu's "Add a chat": the card opens on the picker of the other people. */
const [addRequested, setAddRequested] = createSignal(false);
export const addChatRequested = addRequested;
export const takeAddRequest = () => setAddRequested(false);

/**
 * Opens the card of the person whose chats include `roomId` in the side pane (where chat details goes). If the card is
 * already open it only moves to that person.
 */
export function openContact(roomId: string, options: { adding?: boolean } = {}) {
  setAnchor(roomId);
  setAddRequested(options.adding === true);
  if (pane()?.kind !== "contact") showPane({ kind: "contact" });
}

export function closeContact() {
  setAnchor(null);
  if (pane()?.kind === "contact") closePane();
}

/** Whether the card is open (in the side pane). */
export const contactOpen = () => pane()?.kind === "contact";

/**
 * Where the card is anchored after chat `chatRoom` was taken out of `person` ("Not this person"): the room `next`
 * if it was on that chat (it follows the person's other chats), else where it was.
 */
export function anchorAfterSeparate(anchored: string | null, person: Contact, chatRoom: string, next: string): string | null {
  const chat = person.chats.find((c) => c.roomId === chatRoom);
  return anchored !== null && chat?.roomIds.includes(anchored) ? next : anchored;
}

/** Moves the card to another of the person's rooms (their chat it was on was taken out of them). */
export function followContact(roomId: string) {
  setAnchor(roomId);
}

/** The People entry whose chats include `room`, from the list as shown. */
export function personEntry(rows: readonly ChatRow[], room: string | null): (ChatRow & { person: Contact }) | null {
  if (room === null) return null;
  const found = rows.find((r) => r.person?.chats.some((c) => c.roomIds.includes(room)));
  return found ? (found as ChatRow & { person: Contact }) : null;
}

/** Every room of every chat of the person, for the contacts store. */
export function personRooms(person: Contact): string[] {
  return person.chats.flatMap((c) => c.roomIds);
}

/** A chat's networks as one label ("WhatsApp + Signal"), else its name (a chat with no known network). */
export function chatLabel(chat: Pick<ContactChat, "networks" | "name">): string {
  const names = chat.networks.map((n: Network) => NETWORKS[n]?.name ?? n);
  return names.length > 0 ? names.join(" + ") : chat.name;
}

/** The person's number: the first of their chats that has one. */
export function personPhone(person: Contact): string | null {
  return person.chats.find((c) => c.phone)?.phone ?? null;
}

/** What the card shows as the person's name: the one the user gave them, else their newest chat's. */
export function personName(entry: Pick<ChatRow, "name">, person: Contact): string {
  return person.contactName ?? entry.name;
}

/** Whether the chats could be merged into one chat: two or more. */
export const canMergePerson = (person: Contact) => person.chats.length >= 2;

/**
 * "Not this person" for one of the card's chats: that chat and the person's other chats are different people. Nothing
 * for a person with only that chat. `next` is the room the card moves to when it was on that chat.
 */
export function notThisPerson(person: Contact, chatRoom: string): { change: SettingsChange; next: string } | null {
  const chat = person.chats.find((c) => c.roomId === chatRoom);
  const rest = person.chats.filter((c) => c !== chat);
  if (!chat || rest.length === 0) return null;
  return {
    change: { type: "separateContact", rooms: chat.roomIds, otherRooms: rest.flatMap((c) => c.roomIds) },
    next: rest[0].roomId,
  };
}

/** "Add a chat": the other person's chats join this one's. */
export function addPerson(person: Contact, other: Contact): SettingsChange {
  return { type: "linkContact", rooms: personRooms(person), otherRooms: personRooms(other) };
}

/**
 * Merge: keep the chats together as the contact too (in case the merge is undone later), then merge them into one
 * chat. Both changes are sent in this order.
 */
export function mergePerson(person: Contact): SettingsChange[] | null {
  if (!canMergePerson(person)) return null;
  const [first, ...rest] = person.chats;
  return [
    { type: "linkContact", rooms: first.roomIds, otherRooms: rest.flatMap((c) => c.roomIds) },
    { type: "mergeAll", rooms: person.chats.map((c) => c.roomId) },
  ];
}

/** The rename: a blank name goes back to the newest chat's. */
export function renamePerson(person: Contact, name: string): SettingsChange {
  return { type: "setContactName", rooms: personRooms(person), name: name.trim() === "" ? null : name.trim() };
}

/** The other people "Add a chat" offers, whose name has `query` in it (any case). */
export function addablePeople(rows: readonly ChatRow[], current: ChatRow, query: string): ChatRow[] {
  const q = query.trim().toLowerCase();
  return rows.filter((r) => r.person && r.roomId !== current.roomId && (q === "" || r.name.toLowerCase().includes(q)));
}

// The People view's list: A to Z by the shown name, with a letter header per first letter, and a filter box.

/** What is typed in the People filter box. */
const [peopleQuery, setPeopleQuery] = createSignal("");
export { peopleQuery, setPeopleQuery };

/** The letter a name is listed under: its first letter without accents in capitals, or "#" for anything else. */
export function nameLetter(name: string): string {
  const first = searchKey(name.trim()).charAt(0);
  return /^\p{L}$/u.test(first) ? first.toUpperCase() : "#";
}

const collator = new Intl.Collator("en", { sensitivity: "base", numeric: true });

/** People A to Z by the shown name (omnia's name first), ignoring case and accents; names with no first letter last. */
export function sortPeople<T extends Pick<ChatRow, "name">>(rows: readonly T[]): T[] {
  const key = (r: T) => searchKey(r.name.trim());
  const rank = (r: T) => (nameLetter(r.name) === "#" ? 1 : 0);
  return rows
    .map((row, index) => ({ row, index }))
    .sort((a, b) => rank(a.row) - rank(b.row) || collator.compare(key(a.row), key(b.row)) || a.index - b.index)
    .map(({ row }) => row);
}

/** The People list as shown: sorted, and narrowed to the names that have every word of `query`. */
export function shownPeople<T extends Pick<ChatRow, "name">>(rows: readonly T[], query: string): T[] {
  return sortPeople(matchingChats(rows, query));
}

/** The sorted people with their letter headers in between (rows by index into `rows`). */
export function peopleItems(rows: readonly Pick<ChatRow, "name">[]): ListItem[] {
  const items: ListItem[] = [];
  let letter = "";
  rows.forEach((row, index) => {
    const next = nameLetter(row.name);
    if (next !== letter) {
      letter = next;
      items.push({ kind: "header", key: `letter:${next}`, label: next });
    }
    items.push({ kind: "row", index });
  });
  return items;
}

/** One tab of the chat header: one of the open chat's person's chats. */
export type ChatTab = { roomId: string; label: string; networks: Network[]; current: boolean };

/** The header's network tabs for the open chat: the person's chats (a merged chat is one), or null for fewer than two. */
export function chatTabs(person: Contact | null, openRoom: string | null): ChatTab[] | null {
  if (!person || openRoom === null || person.chats.length < 2) return null;
  if (!person.chats.some((c) => c.roomIds.includes(openRoom))) return null;
  return person.chats.map((c) => ({ roomId: c.roomId, label: chatLabel(c), networks: c.networks, current: c.roomIds.includes(openRoom) }));
}

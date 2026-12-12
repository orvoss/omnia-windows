// What a person of the People view can be done to: the contact card's buttons and the right-click menu of their row
// share these (the pure parts, which changes the buttons make, are in people.ts).

import { core, type ChatRow, type Contact, type ContactChat } from "./core";
import { askForName, attempt, showError, type MenuItem } from "./overlays";
import { anchorAfterSeparate, canMergePerson, chatLabel, contactAnchor, followContact, mergePerson, notThisPerson, openContact, personName, personRooms, renamePerson } from "./people";

/** A People row with its person. */
export type PersonRow = ChatRow & { person: Contact };

/** Asks for a name for the person; a blank one goes back to their newest chat's. */
export function renameContact(row: Pick<ChatRow, "name">, person: Contact) {
  askForName({
    title: "Name this person",
    label: "Name",
    initial: personName(row, person),
    confirm: "Rename",
    optional: true,
    onSubmit: (text) => attempt(core.changeSettings(renamePerson(person, text))),
  });
}

/** Merges the person's chats into one chat: the contact first, so the chats stay together if it's undone later. */
export function mergeContact(person: Contact): Promise<void> {
  const changes = mergePerson(person);
  if (!changes) return Promise.resolve();
  // One after the other.
  return changes.reduce((done, change) => done.then(() => core.changeSettings(change)), Promise.resolve()).catch(showError);
}

/** "Not this person" for one of the person's chats; the card follows if it was on that chat. */
export function separateChat(person: Contact, chatRoom: string) {
  const separate = notThisPerson(person, chatRoom);
  if (!separate) return;
  const anchored = contactAnchor();
  const moved = anchorAfterSeparate(anchored, person, chatRoom, separate.next);
  if (moved !== anchored && moved !== null) followContact(moved);
  attempt(core.changeSettings(separate.change));
}

/** Hides all the person's rooms (the same hide as a chat's). */
export function hideContact(person: Contact) {
  attempt(core.changeSettings({ type: "hide", rooms: personRooms(person), hidden: true }));
}

/** A chat in the "Not this person" menu: its networks, and its own name when that isn't the person's. */
export function separateLabel(chat: Pick<ContactChat, "networks" | "name">, name: string): string {
  return chat.networks.length > 0 && chat.name !== name ? `${chatLabel(chat)} (${chat.name})` : chatLabel(chat);
}

/** The submenu of "Not this person": the person's chats, each taken out of them. */
export function notThisPersonItems(person: Contact, name: string): MenuItem[] {
  return [
    ...person.chats.map((chat): MenuItem => ({ kind: "item", label: separateLabel(chat, name), onSelect: () => separateChat(person, chat.roomId) })),
  ];
}

/**
 * The right-click menu of a person's row: Rename, Merge chats (two or more chats), Add a chat, Not this person (two or
 * more chats, a submenu of the chats) and Hide.
 */
export function personMenuItems(row: PersonRow): MenuItem[] {
  const person = row.person;
  const many = canMergePerson(person);
  const item = (label: string, onSelect: () => void, danger = false): MenuItem => ({ kind: "item", label, onSelect, danger });
  const items: MenuItem[] = [item("Rename…", () => renameContact(row, person))];
  if (many) items.push(item("Merge chats", () => void mergeContact(person)));
  items.push(item("Add a chat…", () => openContact(row.roomId, { adding: true })));
  if (many) items.push({ kind: "submenu", label: "Not this person", items: notThisPersonItems(person, personName(row, person)) });
  items.push({ kind: "separator" }, item("Hide", () => hideContact(person)));
  return items;
}

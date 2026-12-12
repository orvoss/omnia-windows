// New chat with someone new on a bridged network (omnia-android's `OmniaNewChat` screen): what to show for a person
// of a network and for the typed number or username. The searching and starting are the core's
// (core/src/omnia/new_chat.rs, core/src/matrix/new_chat.rs).

import type { BridgeContact, NewChatNetwork } from "./core";
import { NETWORKS } from "./networks";

/** Waits this long after typing stops before the network is searched. */
export const SEARCH_DEBOUNCE_MS = 350;

/** The first thing the bridge knows them by to message them (phone number, username), else their id. */
export function dmIdentifier(contact: BridgeContact): string | null {
  return contact.identifiers.find((i) => i.trim() !== "") ?? (contact.id && contact.id.trim() ? contact.id : null);
}

/** The name to show: the bridge's, else an identifier. */
export function contactName(contact: BridgeContact): string {
  return contact.name && contact.name.trim() ? contact.name : (dmIdentifier(contact) ?? "");
}

/** The line under a name: the number or username, unless that's the name already. */
export function contactDetail(contact: BridgeContact): string | null {
  const detail = dmIdentifier(contact);
  return detail && detail !== contactName(contact) ? detail : null;
}

/** The field's hint: a phone number with country code on phone networks, else a username or name. */
export function fieldHint(network: NewChatNetwork): string {
  return network.phone ? "Phone number, with country code" : "Username or name";
}

/** The "Message ..." row for what was typed (what's shown as typed, the core cleans it up). */
export function typedRowLabel(typed: string): string {
  return `Message ${typed.trim()}`;
}

/** A person can be messaged if they have a chat already or something to start one with. */
export function canMessage(contact: BridgeContact): boolean {
  return contact.dmRoomMxid !== null || dmIdentifier(contact) !== null;
}

export const networkName = (network: NewChatNetwork) => NETWORKS[network.network].name;

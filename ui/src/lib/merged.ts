// Merged chats in the open chat: the Send via bar, the network badges beside messages, and the two settings that
// switch them (per computer, like omnia-android's per-phone ones). The merge picker is in components/Overlays.tsx.

import { createSignal } from "solid-js";
import type { ChatRow, EventEntry, MergeCandidates, Network, SendViaOption } from "./core";
import { NETWORKS } from "./networks";

const SHOW_NETWORKS_KEY = "omnia.mergedShowNetworks";
const SHOW_SEND_VIA_KEY = "omnia.mergedShowSendVia";

type Store = Pick<Storage, "getItem" | "setItem">;
const defaultStore = (): Store | null => {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
};

/** A saved on/off setting; on unless it was turned off. */
export function readFlag(key: string, store: Store | null = defaultStore()): boolean {
  try {
    return store?.getItem(key) !== "0";
  } catch {
    return true;
  }
}

export function writeFlag(key: string, on: boolean, store: Store | null = defaultStore()) {
  try {
    store?.setItem(key, on ? "1" : "0");
  } catch {
    // Storage full or off: the setting just isn't kept.
  }
}

const [showNetworks, setShowNetworks] = createSignal(readFlag(SHOW_NETWORKS_KEY));
const [showSendViaBar, setShowSendViaBar] = createSignal(readFlag(SHOW_SEND_VIA_KEY));

/** Whether messages of a merged chat show their network's badge ("Show networks"). */
export { showNetworks, showSendViaBar };

export function toggleShowNetworks() {
  const next = !showNetworks();
  setShowNetworks(next);
  writeFlag(SHOW_NETWORKS_KEY, next);
}

export function toggleSendViaBar() {
  const next = !showSendViaBar();
  setShowSendViaBar(next);
  writeFlag(SHOW_SEND_VIA_KEY, next);
}

/** What the open chat's `sendVia` event said: where new messages can go, and where they go now. */
export type SendVia = {
  options: SendViaOption[];
  selected: string;
  /** The room of the newest message the other person sent, or null before one has loaded. */
  latestIncoming: string | null;
};

/** Whether the row is a merged chat (several rooms shown as one). */
export function isMerged(row: Pick<ChatRow, "mergedRoomIds">): boolean {
  return row.mergedRoomIds.length > 0;
}

/** The networks of a chat's rooms, each once: the row's own and its merged ones. */
export function chatNetworks(row: Pick<ChatRow, "network" | "mergedNetworks">): Network[] {
  return [...new Set([...(row.network ? [row.network] : []), ...row.mergedNetworks])];
}

/** The Send via bar shows for a merged chat the core gave 2 or more rooms for, unless the user hid it. */
export function sendViaBarShown(sendVia: SendVia | null, enabled: boolean): sendVia is SendVia {
  return enabled && sendVia !== null && sendVia.options.length >= 2;
}

export type SendViaChip = { roomId: string; network: Network | null; label: string; selected: boolean };

/** One chip per option: the network's name, or the room's name if it has no network. */
export function sendViaChips(sendVia: SendVia): SendViaChip[] {
  return sendVia.options.map((o) => ({
    roomId: o.roomId,
    network: o.network,
    label: o.network ? NETWORKS[o.network].name : o.name,
    selected: o.roomId === sendVia.selected,
  }));
}

/** The network whose badge a message shows beside its bubble, if any (merged chats only, and only when turned on). */
export function badgeNetwork(entry: Pick<EventEntry, "network">, show: boolean): Network | null {
  return show ? entry.network : null;
}

/** The room a message's thread lives in: the message's own room, else the open chat's. */
export function threadRoom(entry: Pick<EventEntry, "roomId">, openRoom: string | null): string | null {
  return entry.roomId ?? openRoom;
}

/** The merge picker lists the chat's own rooms ("In this chat", with Take out) only when it has 2 or more. */
export function ownRoomsShown(candidates: Pick<MergeCandidates, "rooms">): boolean {
  return candidates.rooms.length >= 2;
}

/** The other person's network and the chosen one: what a new message on another network than theirs warns about. */
export type SendViaWarning = { theirs: SendViaOption; chosen: SendViaOption };

/**
 * The warning for sending a new message (not an edit or a reply, which go to the replied message's room) on another
 * network than the one the other person last wrote on, or null. `allowed` are the pairs already sent anyway
 * (`"theirs>chosen"` room ids, see `warningKey`).
 */
export function sendViaWarning(sendVia: SendVia | null, mode: "normal" | "edit" | "reply", allowed: ReadonlySet<string> = new Set()): SendViaWarning | null {
  if (!sendVia || mode !== "normal") return null;
  const theirs = sendVia.options.find((o) => o.roomId === sendVia.latestIncoming);
  const chosen = sendVia.options.find((o) => o.roomId === sendVia.selected);
  if (!theirs || !chosen || theirs.roomId === chosen.roomId || theirs.network === chosen.network) return null;
  if (allowed.has(warningKey({ theirs, chosen }))) return null;
  return { theirs, chosen };
}

export const warningKey = (w: SendViaWarning) => `${w.theirs.roomId}>${w.chosen.roomId}`;

const optionLabel = (o: SendViaOption) => (o.network ? NETWORKS[o.network].name : o.name);

/** The dialog's texts, the phone's: the title, the sentence, and the two buttons that send. */
export function sendViaWarningTexts(w: SendViaWarning): { title: string; text: string; switchTo: string; anyway: string } {
  const theirs = optionLabel(w.theirs);
  const chosen = optionLabel(w.chosen);
  return {
    title: `Send on ${chosen}?`,
    text: w.theirs.name.trim()
      ? `${w.theirs.name} last messaged you on ${theirs}, but this message would go on ${chosen}.`
      : `Your last message here came on ${theirs}, but this message would go on ${chosen}.`,
    switchTo: `Send via ${theirs}`,
    anyway: `Send via ${chosen} anyway`,
  };
}

/**
 * The room a scheduled message goes to: a reply's own message's room (so the conversation carries on on that network),
 * else the room picked in the Send via bar, else the open chat's.
 */
export function scheduleRoom(replyRoom: string | null, sendVia: Pick<SendVia, "selected"> | null, openRoom: string | null): string | null {
  return replyRoom ?? sendVia?.selected ?? openRoom;
}

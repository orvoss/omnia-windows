// The open chat's pinned messages, for the banner above the timeline and the pinned list. The core keeps what it has
// fetched, so asking again after every new message is cheap.

import { createSignal } from "solid-js";
import { core, type PinnedMessage } from "./core";
import { session } from "./session";

const [pins, setPins] = createSignal<PinnedMessage[]>([]);

/** The pinned messages of the open chat, oldest pin first. */
export const pinnedMessages = pins;

export function clearPins() {
  setPins([]);
}

/** Asks the core for `roomId`'s pins; ignored if another chat was opened meanwhile. */
export async function refreshPins(roomId: string): Promise<void> {
  try {
    const list = await core.pinnedMessages(roomId);
    if (roomId === session.openRoomId()) setPins(list);
  } catch {
    // The banner is an extra; a failed fetch just leaves the last list.
  }
}

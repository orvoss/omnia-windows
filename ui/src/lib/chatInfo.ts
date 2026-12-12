// What omnia's chat details show for a bridged chat (omnia-android's `OmniaChatInfo`, with the Rust half in
// core/src/omnia/chat_info.rs): the header's subtitle, the people without the bridge bot, hiding, and the message
// search for the chat.

import type { ChatRow, MemberInfo, Network, OpenInApp } from "./core";
import { chatNetworks } from "./merged";
import { NETWORKS } from "./networks";
import { openChatSearchPane } from "./chatSearch";
import { session } from "./session";

/** Whether the chat is bridged from a network (a plain Matrix room isn't). */
export function isBridged(row: Pick<ChatRow, "network" | "mergedNetworks">): boolean {
  return chatNetworks(row).length > 0;
}

/** The header's line under the name: the networks' names, then the person's `identifier` when there is one. */
export function subtitleOf(networks: readonly Network[], identifier: string | null): string | null {
  if (networks.length === 0) return null;
  const names = networks.map((n) => NETWORKS[n].name).join(", ");
  return identifier ? `${names} · ${identifier}` : names;
}

/** The members without the bridges' bots, which are in every bridged room but aren't people in the chat. */
export function withoutBridgeBots(members: readonly MemberInfo[]): MemberInfo[] {
  return members.filter((m) => !m.bridgeBot);
}

/** The apps to open the chat in: one per network, in the rooms' order. */
export function openInApps(details: readonly (OpenInApp | null)[]): OpenInApp[] {
  const seen = new Set<Network>();
  const apps: OpenInApp[] = [];
  for (const app of details) {
    if (app && !seen.has(app.network)) {
      seen.add(app.network);
      apps.push(app);
    }
  }
  return apps;
}

/** The rooms of the chat (a merged chat's every room). */
export function chatRooms(row: Pick<ChatRow, "roomId" | "mergedRoomIds">): string[] {
  return [row.roomId, ...row.mergedRoomIds];
}

/** Whether the chat is hidden: omnia's `hidden` lists its rooms. */
export function isHidden(row: Pick<ChatRow, "roomId" | "mergedRoomIds">): boolean {
  const hidden = (session.settings.hidden as { rooms?: string[] } | undefined)?.rooms ?? [];
  return chatRooms(row).some((id) => hidden.includes(id));
}

/** Whether omnia has its own name for the chat. */
export function hasCustomName(row: Pick<ChatRow, "roomId">): boolean {
  const rooms = (session.settings.chat_overrides as { rooms?: Record<string, { name?: string | null }> } | undefined)?.rooms;
  return !!rooms?.[row.roomId]?.name;
}

/** The sentence Leave asks before it goes ahead: for a bridged chat it says the network isn't left. */
export function leaveText(networks: readonly Network[]): string {
  if (networks.length === 0) return "You'll stop getting its messages.";
  return `This only leaves the chat in omnia, not on ${networks.map((n) => NETWORKS[n].name).join(", ")}.`;
}

/** The search pane over this chat (every room of a merged one): the details' Search button, the chat's menu and Ctrl+F. */
export function openChatSearch(row: Pick<ChatRow, "roomId" | "mergedRoomIds">): void {
  openChatSearchPane(row);
}

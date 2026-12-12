// The settings screen's notification rows: each network's level (synced, `network_notifications`) and sound (this
// computer only), plus other chats and reminders.

import type { DefaultMode, Network, Sound } from "./core";
import { NETWORKS } from "./networks";
import { formatMuteEnd } from "./mutes";
import { notificationSoundLabel } from "./platform";

export type NotifyLevel = "all" | "mentionsOnly" | "off";

export const LEVELS: { level: NotifyLevel; label: string }[] = [
  { level: "all", label: "Every message" },
  { level: "mentionsOnly", label: "Mentions and replies" },
  { level: "off", label: "Nothing" },
];

/** What one-to-one and group chats notify for by default (Element's three, in the same words as the levels). */
export const DEFAULT_MODES: { mode: DefaultMode; label: string }[] = [
  { mode: "all", label: "Every message" },
  { mode: "mentions", label: "Mentions and replies" },
  { mode: "mute", label: "Nothing" },
];

/** The Accounts list's bell: filled for every message, outlined for mentions and replies, slashed for nothing. */
export function bellIcon(level: NotifyLevel): { icon: "bell" | "mutedBell"; filled: boolean } {
  return level === "off" ? { icon: "mutedBell", filled: false } : { icon: "bell", filled: level === "all" };
}

/** What the bell's tooltip and label say: "Telegram: every message". */
export function bellLabel(networkName: string, level: NotifyLevel): string {
  const what = LEVELS.find((l) => l.level === level)?.label ?? "";
  return `${networkName} notifications: ${what.toLowerCase()}`;
}

const SOUND_ORDER: Sound[] = ["default", "im", "mail", "reminder", "sms", "none"];

/** The sounds to pick from, named as this computer calls them (macOS has its own). */
export function soundOptions(ua?: string): { sound: Sound; label: string }[] {
  return SOUND_ORDER.map((sound) => ({ sound, label: notificationSoundLabel(sound, ua) }));
}

export const SOUNDS: { sound: Sound; label: string }[] = soundOptions();

/** One row: a network (with its level and sound), or other chats and reminders (sound only). */
export type SoundRow = { key: string; label: string; network: Network | null };

/** The network's level from the synced `network_notifications` (as the core parsed it); missing means all. */
export function levelOf(networkNotifications: unknown, network: Network): NotifyLevel {
  const networks = (networkNotifications as { networks?: Record<string, unknown> } | undefined)?.networks;
  const level = networks?.[network];
  return level === "mentionsOnly" || level === "off" ? level : "all";
}

/** The rows: the networks that have chats, then any other network set to something (so it can be set back), then
 * other chats and reminders. */
export function soundRows(withChats: readonly Network[], networkNotifications: unknown, sounds: Record<string, Sound>): SoundRow[] {
  const all = Object.keys(NETWORKS) as Network[];
  const set = all.filter((n) => !withChats.includes(n) && (levelOf(networkNotifications, n) !== "all" || n in sounds));
  const networks = all.filter((n) => withChats.includes(n) || set.includes(n));
  return [
    ...networks.map((n) => ({ key: n, label: NETWORKS[n].name, network: n })),
    { key: "matrix", label: "Other chats", network: null },
    { key: "reminders", label: "Reminders", network: null },
  ];
}

/** When a chat's timed mute ends, from the synced `muted_until` (as the core parsed it); null when it has none or it's over. */
export function mutedUntilOf(mutedUntil: unknown, roomId: string, now = Date.now()): number | null {
  const end = (mutedUntil as { rooms?: Record<string, unknown> } | undefined)?.rooms?.[roomId];
  return typeof end === "number" && Number.isFinite(end) && end > now ? end : null;
}

/** What a muted chat's row says: "Muted until 18:30" for a timed mute (the date too when it isn't today), else "Muted". */
export function mutedChatSubtitle(roomId: string, mutedUntil: unknown, now = Date.now()): string {
  const end = mutedUntilOf(mutedUntil, roomId, now);
  return end === null ? "Muted" : `Muted until ${formatMuteEnd(end, now)}`;
}

// omnia's health at a glance (the dot in the chat list's top bar) and the banner for a network that needs the user.
// Ports of omnia-android's `OmniaServerStatus.overall` (core/src/omnia/status.rs too) and `OmniaStatusAlert`.

import type { LinkState, Network, NetworkHealth, ServerStatus, SyncState } from "./core";
import { NETWORKS } from "./networks";

/** The status service rewrites the report at least every 10 minutes; older than this, the server may be down. */
export const STALE_MS = 25 * 60 * 1000;

export type Health = "good" | "warning" | "problem" | "unknown";

const NEEDS_ATTENTION: LinkState[] = ["needsLogin", "error", "bridgeDown", "quiet", "phoneNeeded"];

/** No status has arrived yet (the store's empty default). */
function isEmpty(status: ServerStatus | undefined): status is undefined {
  return !status || (status.checkedAt === null && Object.keys(status.networks ?? {}).length === 0);
}

export function isStale(status: ServerStatus, now: number): boolean {
  return status.checkedAt === null || now - status.checkedAt > STALE_MS;
}

/** When the report will count as stale, so the dot can turn red without a new event. */
export function staleAt(status: ServerStatus | undefined): number | null {
  return status?.checkedAt != null ? status.checkedAt + STALE_MS : null;
}

/** The worst of the networks, the server's own state and this PC's sync (offline counts as a problem). */
export function overallHealth(status: ServerStatus | undefined, sync: SyncState, now: number): Health {
  if (sync === "offline" || sync === "error") return "problem";
  if (isEmpty(status)) return "unknown";
  const states = Object.values(status.networks).map((h) => h!.state);
  if (isStale(status, now) || states.some((s) => s === "needsLogin" || s === "error" || s === "bridgeDown")) return "problem";
  if (states.some((s) => s === "reconnecting" || s === "quiet" || s === "phoneNeeded")) return "warning";
  return "good";
}

/** A network's dot in the Accounts panel (omnia-android's `OmniaStatusDot`); `null` while its state is unknown. */
export function linkHealth(state: LinkState): Health | null {
  if (state === "unknown") return null;
  if (state === "connected") return "good";
  if (state === "reconnecting" || state === "quiet" || state === "phoneNeeded") return "warning";
  return state === "notLoggedIn" ? "unknown" : "problem";
}

/** The server's own health, for its row in the status panel: reporting, stale, or out of reach from this PC. */
export function serverHealth(status: ServerStatus | undefined, sync: SyncState, now: number): Health {
  if (sync === "offline" || sync === "error") return "problem";
  if (isEmpty(status)) return "unknown";
  return isStale(status, now) ? "problem" : "good";
}

export const HEALTH_TEXT: Record<Health, string> = {
  good: "omnia is working",
  warning: "A network is reconnecting or quiet",
  problem: "Something needs attention",
  unknown: "omnia's status",
};

export type StatusAlert = { network: Network; health: NetworkHealth; key: string };

/** Dismissing hides an alert until the network's state changes again (a quiet network: until a message comes in). */
export function alertKey(network: Network, health: NetworkHealth): string {
  return `${network}:${health.state}:${health.state === "quiet" ? health.lastMessageAt : health.since}`;
}

/** The first network that needs attention and hasn't been dismissed, in omnia's network order. */
export function statusAlerts(status: ServerStatus | undefined, dismissed: ReadonlySet<string>): StatusAlert[] {
  const alerts: StatusAlert[] = [];
  if (!status?.networks) return alerts;
  for (const network of Object.keys(NETWORKS) as Network[]) {
    const health = status.networks[network];
    if (!health || !NEEDS_ATTENTION.includes(health.state)) continue;
    const key = alertKey(network, health);
    if (!dismissed.has(key)) alerts.push({ network, health, key });
  }
  // What stops messages comes before what may only be slow.
  return [...alerts.filter((a) => !isMildAlert(a)), ...alerts.filter(isMildAlert)];
}

/** Whether the network still works, as far as omnia knows: gone quiet, or needing its phone soon. */
export const isMildAlert = (alert: StatusAlert) => alert.health.state === "quiet" || alert.health.state === "phoneNeeded";

export function alertText(alert: StatusAlert): string {
  const name = NETWORKS[alert.network].name;
  switch (alert.health.state) {
    case "bridgeDown":
      return `${name} isn't running on the server`;
    case "error":
      return `${name} has a problem`;
    case "phoneNeeded":
      return `${name} needs your phone: open ${name} on it soon`;
    case "quiet":
      return `${name} has gone quiet: check it's still getting messages`;
    default:
      return `${name} is logged out`;
  }
}

/** A single account's short status label in the network detail view. */
export function linkStateText(state: LinkState): string {
  switch (state) {
    case "connected":
      return "Connected";
    case "reconnecting":
      return "Reconnecting…";
    case "needsLogin":
      return "Logged out";
    case "error":
      return "Error";
    case "notLoggedIn":
      return "Not logged in";
    case "bridgeDown":
      return "Bridge not running";
    case "phoneNeeded":
      return "Needs your phone";
    case "quiet":
      return "Quiet";
    default:
      return "";
  }
}

/** A network's line in the status panel, like the phone's Accounts sheet. */
export function stateText(health: NetworkHealth, formatTime: (ms: number) => string): string {
  switch (health.state) {
    case "connected":
      return "Connected";
    case "reconnecting":
      return "Reconnecting…";
    case "needsLogin":
      return "Logged out: log in again";
    case "error":
      return health.message ? `Error: ${health.message}` : "Error";
    case "notLoggedIn":
      return "Not logged in";
    case "bridgeDown":
      return "Bridge not running";
    // The bridge's own words say what to do ("Your phone hasn't been seen in over 12 days...").
    case "phoneNeeded":
      return health.message ?? "Open it on your phone soon, or it stops working";
    case "quiet":
      return `Quiet: no messages since ${health.lastMessageAt !== null ? formatTime(health.lastMessageAt) : "a while"}`;
    default:
      return "Unknown";
  }
}

/** The server's line: all running, or not reporting since the last check. */
export function serverText(status: ServerStatus | undefined, sync: SyncState, now: number, formatTime: (ms: number) => string): string {
  if (sync === "offline" || sync === "error") return "Can't reach the omnia server from this PC. Is Tailscale on?";
  if (isEmpty(status)) return "No status yet";
  if (isStale(status, now)) {
    return status.checkedAt === null ? "Not reporting: the server may be down" : `Not reporting since ${formatTime(status.checkedAt)}: the server may be down`;
  }
  const down = Object.values(status.networks).filter((h) => h!.state === "bridgeDown").length;
  if (down > 0) return `${down} ${down === 1 ? "bridge" : "bridges"} not running`;
  return "All services running";
}

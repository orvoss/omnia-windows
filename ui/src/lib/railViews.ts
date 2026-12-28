// Which views the rail shows and in what order: synced via Matrix global account data
// (`<namespace>.bottom_bar`), with localStorage fallback/migration when no synced `views` exist yet.

import { createSignal } from "solid-js";
import { core, type View } from "./core";
import { session } from "./session";

const KEY = "omnia.railHiddenViews";

/** Views that can't be taken off the rail. */
export const ALWAYS_SHOWN: readonly View[] = ["inbox"];

/**
 * Off the rail until the user has put them there: the rail starts with Inbox, Archive and Reminders, and its More
 * button lists the rest. A rail that was already chosen (or synced) stays as it is.
 *
 * Hidden isn't in More either: the phone's Spaces sheet doesn't list Hidden any more (holding the
 * title opens it), but a bottom bar that already has it keeps it. Someone who has chosen their rail (saved a setting
 * that doesn't hide Hidden) has it on already.
 */
export const OFF_BY_DEFAULT: readonly View[] = ["sendLater", "requests", "lowPriority", "codes", "people", "hidden"];

/** Default desktop order of views when no synced `bottom_bar.views` exists yet. */
export const DEFAULT_ORDER: readonly View[] = [
  "inbox",
  "archive",
  "reminders",
  "sendLater",
  "requests",
  "lowPriority",
  "codes",
  "people",
  "hidden",
];

const VIEW_TO_ACCOUNT_ID: Record<View, string> = {
  inbox: "inbox",
  archive: "archive",
  reminders: "reminders",
  sendLater: "send_later",
  requests: "requests",
  lowPriority: "low_priority",
  hidden: "hidden",
  codes: "codes",
  people: "people",
};

const ACCOUNT_ID_TO_VIEW: Record<string, View> = Object.fromEntries(
  Object.entries(VIEW_TO_ACCOUNT_ID).map(([view, id]) => [id, view as View]),
);

/** Converts a desktop View to its `<namespace>.bottom_bar` account-data ID. */
export function toAccountViewId(view: View): string {
  return VIEW_TO_ACCOUNT_ID[view];
}

/** Converts an account-data view ID to a desktop View, or `null` for unknown/other-platform IDs. */
export function fromAccountViewId(id: string): View | null {
  return ACCOUNT_ID_TO_VIEW[id] ?? null;
}

/** The views off the rail in a saved localStorage setting; `null` (nothing saved yet) means the defaults. */
export function parseHiddenViews(raw: string | null): Set<View> {
  if (raw === null) return new Set(OFF_BY_DEFAULT);
  try {
    const saved = JSON.parse(raw);
    return new Set(
      Array.isArray(saved)
        ? (saved.filter((v) => typeof v === "string" && !ALWAYS_SHOWN.includes(v as View)) as View[])
        : [],
    );
  } catch {
    return new Set(OFF_BY_DEFAULT);
  }
}

/**
 * Resolves the visible views in display order from synced `bottom_bar.views` (when present),
 * falling back to `DEFAULT_ORDER` minus `localHidden` when account data has no `views` yet.
 * Unknown view IDs in `synced` are skipped for display (and preserved on write by core's `BottomBar`).
 */
export function resolveRailViews(
  synced: readonly string[] | null | undefined,
  localHidden: ReadonlySet<View>,
): View[] {
  if (Array.isArray(synced)) {
    const out: View[] = [];
    for (const id of synced) {
      if (typeof id !== "string") continue;
      const view = fromAccountViewId(id);
      if (view && !out.includes(view)) out.push(view);
    }
    for (const required of ALWAYS_SHOWN) {
      if (!out.includes(required)) out.unshift(required);
    }
    return out;
  }
  return DEFAULT_ORDER.filter((v) => ALWAYS_SHOWN.includes(v) || !localHidden.has(v));
}

/** Returns `list` with `view` added (at the end) or removed (never removing `ALWAYS_SHOWN`). */
export function toggledRailView(list: readonly View[], view: View, shown: boolean): View[] {
  if (ALWAYS_SHOWN.includes(view)) return [...list];
  if (shown) return list.includes(view) ? [...list] : [...list, view];
  return list.filter((v) => v !== view);
}

/** Returns `list` with `item` moved to `target`'s position; unknown items leave `list` unchanged. */
export function movedRailView(list: readonly View[], item: View, target: View): View[] {
  const to = list.indexOf(target);
  if (!list.includes(item) || to < 0 || item === target) return [...list];
  const rest = list.filter((v) => v !== item);
  rest.splice(to, 0, item);
  return rest;
}

function load(): Set<View> {
  try {
    return parseHiddenViews(localStorage.getItem(KEY));
  } catch {
    return new Set(OFF_BY_DEFAULT);
  }
}

const [localHidden, setLocalHidden] = createSignal<ReadonlySet<View>>(load());

function syncedAccountViews(): string[] | null | undefined {
  const value = session.settings.bottom_bar as { views?: string[] | null } | undefined;
  return value?.views;
}

/** Visible rail views in their synced (or local fallback) order. */
export function railVisibleViews(): View[] {
  return resolveRailViews(syncedAccountViews(), localHidden());
}

export const railViewHidden = (view: View) => !railVisibleViews().includes(view);

function saveRailViews(next: View[]) {
  const nextHidden = new Set(DEFAULT_ORDER.filter((v) => !ALWAYS_SHOWN.includes(v) && !next.includes(v)));
  setLocalHidden(nextHidden);
  try {
    localStorage.setItem(KEY, JSON.stringify([...nextHidden]));
  } catch {
    // Storage full or blocked: the choice lasts until the window closes.
  }
  core.changeSettings({ type: "setBottomBar", views: next.map(toAccountViewId) }).catch(() => {
    // Offline or signed out: localStorage keeps the choice until synced.
  });
}

export function setRailViewShown(view: View, shown: boolean) {
  if (ALWAYS_SHOWN.includes(view)) return;
  saveRailViews(toggledRailView(railVisibleViews(), view, shown));
}

export function moveRailView(from: View, to: View) {
  const current = railVisibleViews();
  const next = movedRailView(current, from, to);
  if (next.length === current.length && next.every((v, i) => v === current[i])) return;
  saveRailViews(next);
}

// The favourite reactions of a message's menu (synced account data `<namespace>.reactions`, like the
// phone's `OmniaReactionFavourites`), and changing them from Settings.

import { core } from "./core";
import { session } from "./session";

/** The phone's default favourites (core/src/omnia/reactions.rs), until the synced ones arrive. */
export const DEFAULT_FAVOURITES = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

export function favourites(): string[] {
  const value = session.settings.reactions as { favourites?: string[] } | undefined;
  return value?.favourites?.length ? value.favourites : DEFAULT_FAVOURITES;
}

/** `list` with `emoji` added at the end (once), or taken out: the phone's editor. */
export function toggledFavourite(list: readonly string[], emoji: string): string[] {
  return list.includes(emoji) ? list.filter((e) => e !== emoji) : [...list, emoji];
}

/** `list` with `item` moved to where `target` is (before it when moving back, after it when moving forward): the
 * favourites reordered by dragging (the phone's `omniaMoved`). An unknown item or target leaves the list as it is. */
export function movedFavourite(list: readonly string[], item: string, target: string): string[] {
  const to = list.indexOf(target);
  if (!list.includes(item) || to < 0 || item === target) return [...list];
  const rest = list.filter((e) => e !== item);
  rest.splice(to, 0, item);
  return rest;
}

export function setFavourites(list: string[]): Promise<void> {
  return core.changeSettings({ type: "setFavouriteReactions", favourites: list });
}

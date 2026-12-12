// The emoji picker's data and logic. The emoji, their names and keywords come from `emojibase-data` (CLDR), made
// compact by scripts/gen-emoji.mjs into emojiData.json.

import data from "./emojiData.json";

export type EmojiItem = {
  emoji: string;
  name: string;
  /** Lower-cased name and keywords, for searching. */
  search: string;
  /** The five skin tones (light to dark), for an emoji that has them. */
  skins: string[] | null;
};

export type EmojiGroup = { name: string; icon: string; items: EmojiItem[] };

export const EMOJI_GROUPS: EmojiGroup[] = (data.groups as { name: string; icon: string; items: unknown[][] }[]).map((g) => ({
  name: g.name,
  icon: g.icon,
  items: g.items.map((i) => ({
    emoji: i[0] as string,
    name: i[1] as string,
    search: `${i[1]} ${i[2]}`.toLowerCase(),
    skins: (i[3] as string[] | undefined) ?? null,
  })),
}));

/** The skin tones the picker offers: 0 is the default yellow, 1 to 5 light to dark. */
export const SKIN_TONES = [0, 1, 2, 3, 4, 5] as const;
export type SkinTone = (typeof SKIN_TONES)[number];
/** Swatches for the tone buttons: a waving hand in each. */
export const TONE_SWATCHES = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"];

/** The emoji in the chosen skin tone, if it has tones. */
export function withTone(item: EmojiItem, tone: SkinTone): string {
  return tone > 0 && item.skins ? item.skins[tone - 1] : item.emoji;
}

const withoutVariation = (emoji: string) => emoji.replace(/️/g, "");

/** Which emoji fit `allowed` (a network that takes only some reactions), compared without variation selectors.
 * `null` allows everything. */
export function allowedFilter(allowed: readonly string[] | null): (emoji: string) => boolean {
  if (!allowed) return () => true;
  const set = new Set(allowed.map(withoutVariation));
  return (emoji) => set.has(withoutVariation(emoji));
}

/** Emoji whose name or keywords match every word of `query` (as the start of a word, or inside the name), the
 * best matches first: name starts with the query, then a word of the name does, then keywords. */
export function searchEmoji(items: readonly EmojiItem[], query: string): EmojiItem[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const scored: [number, number, EmojiItem][] = [];
  items.forEach((item, index) => {
    let score = 0;
    for (const word of words) {
      const name = item.name.toLowerCase();
      if (name.startsWith(word)) score += 4;
      else if (name.includes(` ${word}`)) score += 3;
      else if (item.search.includes(` ${word}`)) score += 2;
      else if (name.includes(word)) score += 1;
      else return;
    }
    scored.push([score, index, item]);
  });
  return scored.sort((a, b) => b[0] - a[0] || a[1] - b[1]).map((s) => s[2]);
}

const RECENT_KEY = "omnia.recentEmoji";
const TONE_KEY = "omnia.emojiSkinTone";
const MAX_RECENT = 32;

type Store = Pick<Storage, "getItem" | "setItem">;
const defaultStore = (): Store | null => {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
};

/** The emoji used lately, newest first. */
export function recentEmoji(store: Store | null = defaultStore()): string[] {
  try {
    const list = JSON.parse(store?.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(list) ? list.filter((e): e is string => typeof e === "string").slice(0, MAX_RECENT) : [];
  } catch {
    return [];
  }
}

/** Puts `emoji` first among the recent ones. */
export function rememberEmoji(emoji: string, store: Store | null = defaultStore()): string[] {
  const list = [emoji, ...recentEmoji(store).filter((e) => e !== emoji)].slice(0, MAX_RECENT);
  try {
    store?.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    // Storage full or off: the list just isn't kept.
  }
  return list;
}

export function savedTone(store: Store | null = defaultStore()): SkinTone {
  const n = Number(store?.getItem(TONE_KEY) ?? 0);
  return Number.isInteger(n) && n >= 0 && n <= 5 ? (n as SkinTone) : 0;
}

export function saveTone(tone: SkinTone, store: Store | null = defaultStore()) {
  try {
    store?.setItem(TONE_KEY, String(tone));
  } catch {
    // As above.
  }
}

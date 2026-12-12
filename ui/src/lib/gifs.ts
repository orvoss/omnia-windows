// The GIF picker's helpers. The search itself is the core's (core/src/gifs.rs, KLIPY).

/** One GIF in the picker (core/src/gifs.rs `Gif`). */
export type Gif = {
  id: string;
  title: string;
  /** The small animated picture shown in the picker, loaded straight from KLIPY. */
  preview: string;
  width: number;
  height: number;
  /** The GIF that's sent. */
  send: string;
  placeholder: string | null;
};

export type GifPage = { gifs: Gif[]; hasNext: boolean };

/** Whether the GIF picker has a KLIPY key available (core/src/gifs.rs `GifStatus`). */
export type GifStatus = { configured: boolean; builtIn: boolean };

/** Whether an image message is a GIF (which must load full bytes instead of a static thumbnail to stay animated). */
export function isGifMedia(mime: string | null | undefined, filename?: string | null): boolean {
  return mime?.toLowerCase() === "image/gif" || (!!filename && /\.gif$/i.test(filename));
}

const CUSTOMER_KEY = "omnia.gifCustomerId";

/** A random id that stays the same on this computer, which KLIPY asks for to tailor results (not the account). */
export function gifCustomerId(store: Pick<Storage, "getItem" | "setItem"> | null = safeStorage()): string {
  try {
    const saved = store?.getItem(CUSTOMER_KEY);
    if (saved) return saved;
    const id = crypto.randomUUID();
    store?.setItem(CUSTOMER_KEY, id);
    return id;
  } catch {
    return "";
  }
}

/** The country part of the language, as KLIPY's `locale` (ISO 3166 alpha-2), if there is one. */
export function gifLocale(language: string = navigator.language): string | null {
  const region = language.split(/[-_]/)[1];
  return region && /^[A-Za-z]{2}$/.test(region) ? region.toLowerCase() : null;
}

/** Splits GIFs into `count` columns, each GIF into the shortest so far, keeping KLIPY's order down the grid. */
export function gifColumns(gifs: Gif[], count: number): Gif[][] {
  const columns: Gif[][] = Array.from({ length: count }, () => []);
  const heights = new Array<number>(count).fill(0);
  for (const gif of gifs) {
    const shortest = heights.indexOf(Math.min(...heights));
    columns[shortest].push(gif);
    heights[shortest] += gif.width > 0 ? gif.height / gif.width : 1;
  }
  return columns;
}

function safeStorage(): Storage | null {
  try {
    return localStorage;
  } catch {
    return null;
  }
}

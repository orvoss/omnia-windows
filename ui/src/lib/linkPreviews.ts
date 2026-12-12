// Link previews under text messages. The bridges' own (`com.beeper.linkpreviews`) come with the message from the core;
// without one, the first link (`linkPreviewUrl`, chosen by the core's `preview_url_in`: not a matrix.to or reel link) is
// asked of the homeserver, which fetches the page (the PC never does) and may have previews off. Asked once per link,
// and only for messages that scroll into view.

import { createSignal } from "solid-js";
import { core, type LinkPreview } from "./core";
import { fileUrl, thumbnailUrl } from "./media";

/** How long a failed ask waits before it's made again (the phone's 10 minutes; the core waits the same). */
export const FAILURE_RETRY_MS = 10 * 60 * 1000;

/** How many previews are kept; the least recently used go first. */
export const MAX_PREVIEWS = 300;

/** A map of at most `max` entries: reading an entry makes it the newest, adding one past `max` drops the oldest. */
export class LruCache<K, V> {
  private readonly map = new Map<K, V>();
  constructor(readonly max: number) {}

  get size(): number {
    return this.map.size;
  }

  /** The entry, made the newest. */
  get(key: K): V | undefined {
    if (!this.map.has(key)) return undefined;
    const value = this.map.get(key)!;
    this.map.delete(key);
    this.map.set(key, value);
    return value;
  }

  /** The entry, without touching its age. */
  peek(key: K): V | undefined {
    return this.map.get(key);
  }

  set(key: K, value: V): void {
    this.map.delete(key);
    this.map.set(key, value);
    while (this.map.size > this.max) this.map.delete(this.map.keys().next().value as K);
  }

  delete(key: K): void {
    this.map.delete(key);
  }

  keys(): K[] {
    return [...this.map.keys()];
  }
}

const previews = new LruCache<string, Promise<LinkPreview | null>>(MAX_PREVIEWS);

// Whether cards show at all (Settings → Reactions and Writing → Link Previews, this computer's `linkPreviews`).
// On until the saved setting says otherwise.
const [enabled, setEnabled] = createSignal(true);
let loaded = false;

/** Whether link previews are on. Reactive; the first call reads the saved setting. */
export function linkPreviewsOn(): boolean {
  if (!loaded) {
    loaded = true;
    try {
      core.desktopSettings().then((s) => setEnabled(s.linkPreviews !== false), () => {});
    } catch {
      // No core to ask (tests); it stays on.
    }
  }
  return enabled();
}

/** Turns link previews on or off (Settings does, once the change is saved). */
export function setLinkPreviewsOn(on: boolean): void {
  loaded = true;
  setEnabled(on);
}

/** The preview of `url`, asked of the core once; a failure (or a server with previews off) is asked again after 10 minutes. */
export function previewOf(url: string): Promise<LinkPreview | null> {
  let found = previews.get(url);
  if (!found) {
    const asked = core.linkPreview(url).catch(() => null);
    found = asked;
    previews.set(url, asked);
    void asked.then((p) => p === null && setTimeout(() => previews.peek(url) === asked && previews.delete(url), FAILURE_RETRY_MS));
  }
  return found;
}

/** `previewOf(url)`, or `null` without asking anything while link previews are off. */
export function previewIfOn(url: string): Promise<LinkPreview | null> {
  return linkPreviewsOn() ? previewOf(url) : Promise.resolve(null);
}

/** The URL of a preview card's picture: a bridge's (maybe encrypted) file, else the server's `mxc://` copy. */
export function previewImage(p: Pick<LinkPreview, "image" | "imageMedia">, size: number): string | null {
  return p.imageMedia ? fileUrl(p.imageMedia, size) : thumbnailUrl(p.image, size);
}

/** "example.org" for a link, for the card's site line when the page names none. */
export function siteOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

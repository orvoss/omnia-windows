// Pictures come from the core through the `omnia-media` protocol (app/src/media.rs), never through JSON.

import { invoke } from "@tauri-apps/api/core";

/** Windows' WebView2 serves custom protocols as `http://<scheme>.localhost`; WebKitGTK as `<scheme>://localhost`. */
function base(windows: boolean, scheme = "omnia-media"): string {
  return windows ? `http://${scheme}.localhost` : `${scheme}://localhost`;
}

const isWindows = () => typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");

/**
 * The URL of an `mxc://` picture's thumbnail at `size` CSS pixels (doubled on a high-DPI screen), or null if it isn't
 * an `mxc://` URL. The fake core has no media, so none there.
 */
export function thumbnailUrl(mxc: string | null | undefined, size: number, scale = globalThis.devicePixelRatio ?? 1, windows = isWindows()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  const match = mxc?.match(/^mxc:\/\/([A-Za-z0-9.:[\]_-]+)\/([A-Za-z0-9_-]+)$/);
  if (!match) return null;
  return `${base(windows)}/thumbnail/${match[1]}/${match[2]}?size=${Math.ceil(size * Math.max(1, scale))}`;
}

/**
 * The URL of a message's file, or of its thumbnail at about `size` CSS pixels. Encrypted files have no server
 * thumbnails, so they come whole either way.
 */
export function fileUrl(ref: { key: string; encrypted: boolean } | null | undefined, size?: number, scale = globalThis.devicePixelRatio ?? 1, windows = isWindows()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  if (!ref || !/^[A-Za-z0-9:[\]_-][A-Za-z0-9.:[\]_-]*\/[A-Za-z0-9_-]+$/.test(ref.key)) return null;
  const query = size !== undefined && !ref.encrypted ? `?size=${Math.ceil(size * Math.max(1, scale))}` : "";
  return `${base(windows)}/file/${ref.key}${query}`;
}

/** Where the Linux app's local video server is (app/src/stream_http.rs), from `loadStreamBase`. */
let linuxStreamBaseValue: string | undefined;
const linuxStreamBase = (): string | undefined => linuxStreamBaseValue;

/** Asks the app where the Linux video server is, before the page renders. Nothing to ask elsewhere or in the fake core. */
export async function loadStreamBase(windows = isWindows()): Promise<void> {
  if (windows || (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1")) return;
  try {
    linuxStreamBaseValue = (await invoke<string | null>("stream_base")) ?? undefined;
  } catch {
    // No server: videos fall back to the `omnia-stream` protocol.
  }
}

/**
 * The URL a `<video>` plays a message's video from: the `omnia-stream` protocol (app/src/stream.rs), which fetches only
 * the parts the player asks for. On Linux it's the app's local HTTP server instead, which answers the same way:
 * WebKitGTK's player won't load a custom scheme. Null when there's no usable file (and in the fake core).
 */
export function streamUrl(ref: { key: string } | null | undefined, windows = isWindows(), linuxBase = linuxStreamBase()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  if (!ref || !/^[A-Za-z0-9:[\]_-][A-Za-z0-9.:[\]_-]*\/[A-Za-z0-9_-]+$/.test(ref.key)) return null;
  if (!windows && linuxBase) return `${linuxBase}/${ref.key}`;
  return `${base(windows, "omnia-stream")}/${ref.key}`;
}

/**
 * The URL an `<audio>` plays a message's file from (voice messages): `fileUrl`, but on Linux through the app's local
 * server, since WebKitGTK's player won't load a custom scheme.
 */
export function audioUrl(ref: { key: string; encrypted: boolean } | null | undefined, windows = isWindows(), linuxBase = linuxStreamBase()): string | null {
  const url = fileUrl(ref, undefined, 1, windows);
  return url && playable(url, windows, linuxBase);
}

/** `url` (an `omnia-media` one) as `<audio>` and `<video>` can load it: on Linux, from the local server. */
function playable(url: string, windows: boolean, linuxBase: string | undefined): string {
  return !windows && linuxBase ? `${linuxBase}/.media${url.slice(base(windows).length)}` : url;
}

/** A Telegram profile's picture (`user:<id>`, `chat:<id>` or `channel:<id>`); the image 404s when it has none. */
export function telegramAvatarUrl(peer: string | null | undefined, windows = isWindows()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  if (!peer || !/^(user|chat|channel):\d+$/.test(peer)) return null;
  return `${base(windows)}/tg-avatar/${encodeURIComponent(peer)}`;
}

/**
 * A comment sender's picture: a Telegram profile's (`user:<id>`...) from omnia's server, or in a bridged discussion
 * group's comments their Matrix picture (`mxc:mxc://server/id`) at about `size` CSS pixels. Null for anyone else
 * (a Matrix user id when they have no picture), so the initial shows.
 */
export function commentAvatarUrl(peer: string | null | undefined, size = 32, windows = isWindows()): string | null {
  if (peer?.startsWith("mxc:")) return thumbnailUrl(peer.slice("mxc:".length), size, undefined, windows);
  return telegramAvatarUrl(peer, windows);
}

function commentPath(kind: string, room: string, eventId: string, comment: number): string {
  return `${kind}/${encodeURIComponent(room)}/${encodeURIComponent(eventId)}/${comment}`;
}

/** A small picture of a Telegram comment's photo, video or sticker (JPEG); 404 when it has none. */
export function telegramCommentMediaUrl(room: string, eventId: string, comment: number, windows = isWindows()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  return `${base(windows)}/${commentPath("tg-comment-media", room, eventId, comment)}`;
}

/** A Telegram comment's file, for `<audio>` and `<video>` (takes `Range` requests). */
export function telegramCommentFileUrl(room: string, eventId: string, comment: number, windows = isWindows(), linuxBase = linuxStreamBase()): string | null {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") return null;
  return playable(`${base(windows)}/${commentPath("tg-comment-file", room, eventId, comment)}`, windows, linuxBase);
}

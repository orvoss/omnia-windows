// How messages are drawn and what their menu offers, kept apart from the components so it can be tested.

import type { Content, EventEntry, MessageActions, MessageShield } from "./core";

/** The biggest box a photo or video takes in the timeline (CSS px). */
export const MEDIA_MAX = { width: 320, height: 360 };
/** Stickers are smaller, like on the phone. */
export const STICKER_MAX = { width: 180, height: 180 };

/** A photo's box: its own shape scaled to fit `max`, or a square when the event doesn't say. */
export function mediaBox(width: number | null, height: number | null, max = MEDIA_MAX): { width: number; height: number } {
  if (!width || !height || width <= 0 || height <= 0) return { width: Math.min(max.width, max.height), height: Math.min(max.width, max.height) };
  const scale = Math.min(1, max.width / width, max.height / height);
  // Very thin pictures still get a box that can be clicked.
  return { width: Math.max(80, Math.round(width * scale)), height: Math.max(60, Math.round(height * scale)) };
}

/** `m:ss` (or `h:mm:ss`) for a voice message or video. */
export function duration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) return "";
  const total = Math.round(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** A file's size as people write it. */
export function fileSize(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || bytes < 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1).replace(/\.0$/, "")} MB`;
  return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
}

/** The point of a `geo:` URI (RFC 5870), or null. */
export function geoPoint(uri: string): { lat: number; lon: number } | null {
  const match = uri.match(/^geo:(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)/i);
  if (!match) return null;
  const lat = Number(match[1]);
  const lon = Number(match[2]);
  if (Math.abs(lat) > 90 || Math.abs(lon) > 180) return null;
  return { lat, lon };
}

/** Where a location opens: OpenStreetMap, which needs no account or key. */
export function mapLink(uri: string): string | null {
  const p = geoPoint(uri);
  return p ? `https://www.openstreetmap.org/?mlat=${p.lat}&mlon=${p.lon}#map=16/${p.lat}/${p.lon}` : null;
}

export type MapTile = { url: string; left: number; top: number };

/** The OpenStreetMap tiles (256 px, Web Mercator) that cover a `width` x `height` box centred on a point at `zoom`,
 * each with where it sits in the box. */
export function mapTiles(lat: number, lon: number, zoom: number, width: number, height: number): MapTile[] {
  const n = 2 ** zoom;
  const rad = (lat * Math.PI) / 180;
  const x = ((lon + 180) / 360) * n * 256;
  const y = ((1 - Math.log(Math.tan(rad) + 1 / Math.cos(rad)) / Math.PI) / 2) * n * 256;
  const left = x - width / 2;
  const top = y - height / 2;
  const tiles: MapTile[] = [];
  for (let ty = Math.floor(top / 256); ty <= Math.floor((top + height - 1) / 256); ty++) {
    if (ty < 0 || ty >= n) continue;
    for (let tx = Math.floor(left / 256); tx <= Math.floor((left + width - 1) / 256); tx++) {
      const wrapped = ((tx % n) + n) % n;
      tiles.push({ url: `https://tile.openstreetmap.org/${zoom}/${wrapped}/${ty}.png`, left: Math.round(tx * 256 - left), top: Math.round(ty * 256 - top) });
    }
  }
  return tiles;
}

/** The voice message's bars: `count` of them from the event's waveform (0-1024 per MSC3246), 0-1 each. */
export function waveformBars(waveform: readonly number[], count = 40): number[] {
  if (waveform.length === 0) return Array.from({ length: count }, () => 0.3);
  const bars: number[] = [];
  for (let i = 0; i < count; i++) {
    const from = Math.floor((i * waveform.length) / count);
    const to = Math.max(from + 1, Math.floor(((i + 1) * waveform.length) / count));
    const slice = waveform.slice(from, to);
    const peak = Math.max(...slice);
    bars.push(Math.max(0.08, Math.min(1, peak / 1024)));
  }
  return bars;
}

/** The reactions pill of the hover bar and menu: the user's favourites, only those the network takes if it limits them. */
export function quickReactions(favourites: readonly string[], allowed: readonly string[] | null): string[] {
  return allowed ? favourites.filter((f) => allowed.includes(f)) : [...favourites];
}

/** Whether a message is drawn as a bubble (not a centred info line). */
export function isBubble(content: Content): boolean {
  return content.type !== "info";
}

/** Whether a message's content is media drawn without the bubble's padding. */
export function isMedia(content: Content): boolean {
  return content.type === "image" || content.type === "video" || content.type === "sticker" || content.type === "album";
}

/** A message whose text can be edited in the composer: the text, or a file's caption. */
export function editableText(content: Content): string {
  switch (content.type) {
    case "text":
    case "emote":
    case "notice":
      return content.body;
    case "image":
    case "video":
    case "file":
      return content.caption ?? "";
    case "audio":
      return content.caption ?? "";
    default:
      return "";
  }
}

/** The newest message of the user's that can be edited (Up in an empty composer). */
export function lastOwnEditable(list: readonly { kind: string }[]): EventEntry | null {
  for (let i = list.length - 1; i >= 0; i--) {
    const e = list[i];
    if (e.kind !== "event") continue;
    const ev = e as EventEntry;
    if (ev.own && ev.eventId && (ev.content.type === "text" || ev.content.type === "emote")) return ev;
  }
  return null;
}

export type MessageMenuAction =
  | "reply"
  | "thread"
  | "quote"
  | "edit"
  | "copy"
  | "makeTask"
  | "copyLink"
  | "forward"
  | "openInTelegram"
  | "pin"
  | "unpin"
  | "endPoll"
  | "retry"
  | "cancel"
  | "viewSource"
  | "report"
  | "reportAd"
  | "remove";

/** The menu's items in the phone's order (reactions are the pill above them). */
export function messageMenu(actions: MessageActions, telegram = false): MessageMenuAction[] {
  const order: [MessageMenuAction, boolean][] = [
    ["retry", actions.retry],
    ["cancel", actions.cancel && actions.retry],
    ["reply", actions.reply],
    ["thread", actions.thread],
    ["quote", actions.copy],
    ["edit", actions.edit],
    ["copy", actions.copy],
    ["makeTask", actions.copy],
    ["copyLink", actions.copyLink],
    ["forward", actions.forward],
    ["openInTelegram", telegram],
    ["pin", actions.pin],
    ["unpin", actions.unpin],
    ["endPoll", actions.endPoll],
    ["viewSource", actions.viewSource],
    ["report", actions.report],
    ["reportAd", actions.reportAd],
    ["remove", actions.remove],
  ];
  return order.filter(([, on]) => on).map(([a]) => a);
}

export const MENU_LABELS: Record<MessageMenuAction, string> = {
  reply: "Reply",
  thread: "Reply in thread",
  quote: "Quote",
  edit: "Edit",
  copy: "Copy text",
  makeTask: "Make task",
  copyLink: "Copy link",
  forward: "Forward",
  report: "Report",
  reportAd: "Report as ad",
  openInTelegram: "Open in Telegram",
  pin: "Pin",
  unpin: "Unpin",
  endPoll: "End poll",
  retry: "Send again",
  cancel: "Don't send",
  viewSource: "View source",
  remove: "Remove",
};

/** A matrix.to link to a message, for Copy link. */
export function messageLink(roomId: string, eventId: string): string {
  return `https://matrix.to/#/${encodeURIComponent(roomId)}/${encodeURIComponent(eventId)}`;
}

/** "Ana is typing", "Ana and Ben are typing", "Ana, Ben and 2 others are typing". */
export function typingText(names: readonly string[]): string {
  if (names.length === 0) return "";
  if (names.length === 1) return `${names[0]} is typing`;
  if (names.length === 2) return `${names[0]} and ${names[1]} are typing`;
  const others = names.length - 2;
  return `${names[0]}, ${names[1]} and ${others} ${others === 1 ? "other" : "others"} are typing`;
}

export type TextPart = { text: string; url?: string };

const URL_PATTERN = /\b(?:https?:\/\/|www\.)[^\s<>"]+/gi;

/** Plain text cut into text and links (http, https and www. ones), without the punctuation that ends a sentence. */
export function linkify(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  for (const match of text.matchAll(URL_PATTERN)) {
    let url = match[0];
    // A sentence's full stop or a closing bracket that wasn't opened in the link isn't part of it.
    while (/[.,!?;:'")\]]$/.test(url)) {
      const end = url[url.length - 1];
      if (end === ")" && (url.match(/\(/g)?.length ?? 0) >= (url.match(/\)/g)?.length ?? 0)) break;
      url = url.slice(0, -1);
    }
    const start = match.index ?? 0;
    if (start > last) parts.push({ text: text.slice(last, start) });
    parts.push({ text: url, url: url.startsWith("www.") ? `https://${url}` : url });
    last = start + url.length;
  }
  if (last < text.length) parts.push({ text: text.slice(last) });
  return parts;
}

/** Whether a link may open outside omnia (web links and mail only). */
export function isOpenableLink(href: string): boolean {
  return /^(https?:|mailto:)/i.test(href);
}

/** What a message's shield says (Element's wording); only the warnings omnia keeps reach the UI. */
export function shieldText(code: MessageShield["code"]): string {
  switch (code) {
    case "sentInClear":
      return "Not encrypted";
    case "unknownDevice":
      return "Encrypted by an unknown or deleted device";
    case "unsignedDevice":
      return "Encrypted by a device not verified by its owner";
    case "unverifiedIdentity":
      return "Encrypted by someone who isn't verified";
    case "authenticityNotGuaranteed":
      return "The authenticity of this encrypted message can't be guaranteed on this device";
    case "verificationViolation":
      return "The sender's identity has changed since they were verified";
    case "mismatchedSender":
      return "The sender doesn't match the device that encrypted it";
  }
}

/** The bridge said the network refused it (a red mark on any own message, unless it never left this computer). */
export function showsNotDelivered(e: Pick<EventEntry, "delivery" | "sendState">): boolean {
  return e.delivery === "failed" && e.sendState !== "failed" && e.sendState !== "sending";
}

/** The filled check in place of nothing: delivered, and nobody has read it (their avatars show then). */
export function showsDelivered(e: Pick<EventEntry, "delivery" | "sendState" | "readBy">): boolean {
  return e.delivery === "delivered" && e.readBy.length === 0 && (e.sendState === null || e.sendState === "sent");
}

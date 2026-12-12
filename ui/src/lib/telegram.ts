// Telegram extras, WhatsApp polls and Top messages: what the Telegram bridge drops from messages (their albums, bot
// buttons and reaction counts, from omnia's server), merged into the timeline. Ports of omnia-android's
// `OmniaTelegramReactionCounts`, `OmniaTooLargeFile`, `OmniaWhatsAppPoll` and `OmniaTopMessages`.

import type { ChatRow, EventEntry, Reaction } from "./core";

export type TgButton = {
  text: string;
  type: "url" | "callback" | "copy" | "text" | "other";
  url: string | null;
  /** A callback's data (base64), sent back with the press. */
  data: string | null;
  copy: string | null;
};

/** Someone on Telegram; `id` is `user:<id>`, `chat:<id>` or `channel:<id>`, for `telegramAvatarUrl`. */
export type TgPeer = { id: string; name: string };

/** In a discussion group: the channel post a message is Telegram's automatic copy of. */
export type TgChannelPost = { room: string | null; eventId: string | null; link: string | null };

/** What the Telegram bridge drops from a message (core/src/omnia/telegram_extras.rs `MessageExtras`). */
export type TgExtras = {
  /** Telegram's album (grouped_id). */
  album: string | null;
  buttons: TgButton[][];
  /** A `tg://` link that opens the message in Telegram. */
  link: string | null;
  /** Telegram's reaction counts, most first. */
  reactions: [string, number][];
  /** How many comments a channel post has, or null/absent if it has no comment section. */
  comments?: number | null;
  /** The latest few commenters of a post. */
  commenters?: TgPeer[];
  /** The post has comments the user hasn't read. */
  commentsUnread?: boolean;
  /** In a discussion group: the channel post this message is the copy of. */
  channelPost?: TgChannelPost | null;
};

/** A comment under a Telegram channel post (core/src/omnia/telegram_extras.rs `Comment`). */
export type TgComment = {
  id: number;
  sender: string;
  text: string;
  timestamp: number;
  /** Its links, those hidden behind text included: [text, url]. */
  links: [string, string][];
  /** "photo", "video", "sticker", "voice" or "file": media shown in Telegram. */
  media: string | null;
  link: string | null;
  /** Who wrote it (`user:<id>`...), for their picture; `mxc:<mxc:// URL>` (their Matrix picture) in a bridged group's, and
   * their Matrix user id when they have none (`commentAvatarUrl`). */
  senderPeer: string | null;
  /** The comment this one answers, or null when it answers the post. */
  replyTo: number | null;
  /** `telegramCommentMediaUrl` has a picture of its photo, video or sticker. */
  hasThumb: boolean;
  /** Telegram's reaction counts, most first. */
  reactions: [string, number][];
  /** A voice message's or video's length in seconds. */
  duration: number | null;
  /** Its file's type, size in bytes and name (`telegramCommentFileUrl`, `openTelegramCommentFile`). */
  mime: string | null;
  size: number | null;
  fileName: string | null;
  /** The user's own reactions to it. */
  chosen: string[];
};

/** The chat a channel is linked to: its discussion group, or (for a group) its channel. */
export type TgLinkedChat = {
  /** The linked chat is the discussion group (this chat is the channel). */
  isGroup: boolean;
  title: string;
  /** Its Matrix room, when it's bridged. */
  room: string | null;
  /** Opens it in Telegram. */
  link: string | null;
  /** Its unread notifications, when its room is joined here. */
  unread: number;
};

/** The largest file the server posts as a comment, and the longest caption. */
export const COMMENT_UPLOAD_MAX = 20 * 1024 * 1024;
export const COMMENT_CAPTION_MAX = 1024;

/**
 * A post's comments, oldest first. `live` ones are read from the bridged discussion group's Matrix room, which keeps
 * them current (`telegramComments` events): they aren't asked for again. Others come from omnia's server.
 */
export type TgComments = { total: number; link: string | null; comments: TgComment[]; live?: boolean };

/** "1 comment", "12 comments". */
export function commentsLabel(count: number): string {
  return count === 1 ? "1 comment" : `${count} comments`;
}

/** What a comment's media says (it opens in Telegram). */
export function commentMediaLabel(media: string): string {
  switch (media) {
    case "photo":
      return "📷 Photo (open in Telegram)";
    case "video":
      return "🎬 Video (open in Telegram)";
    case "sticker":
      return "Sticker";
    case "voice":
      return "🎤 Voice message (open in Telegram)";
    default:
      return "📎 File (open in Telegram)";
  }
}

export type PressAnswer = { message: string | null; alert: boolean; url: string | null };

export type TgTopMessage = {
  room: string;
  telegramId: number;
  eventId: string | null;
  sender: string;
  link: string | null;
  text: string;
  hasMedia: boolean;
  timestamp: number;
  reactions: [string, number][];
  total: number;
};

export type TgTop = { telegramRooms: string[]; messages: TgTopMessage[] };

/** Extras by event id. */
export type ExtrasMap = Readonly<Record<string, TgExtras | undefined>>;

/** Whether the chat is a Telegram chat (or a merged one with a Telegram room). */
export function isTelegramChat(row: Pick<ChatRow, "network" | "mergedNetworks"> | null | undefined): boolean {
  return !!row && (row.network === "telegram" || row.mergedNetworks.includes("telegram"));
}

/** Whether the chat is a WhatsApp chat. */
export function isWhatsAppChat(row: Pick<ChatRow, "network" | "mergedNetworks"> | null | undefined): boolean {
  return !!row && (row.network === "whatsapp" || row.mergedNetworks.includes("whatsapp"));
}

/** Telegram's "❤" is Matrix's "❤️": emoji are compared without the variation selector. */
const bare = (emoji: string) => emoji.replace(/️/g, "");

/**
 * Telegram's reaction counts merged into a message's reactions: the bridge can't bring over reactions it can't say who
 * sent, which is all of a channel's. Each emoji shows the larger of the two counts; the people listed are still only
 * those Matrix knows. Returns `reactions` itself when nothing changes.
 */
export function withTelegramCounts(reactions: readonly Reaction[], counts: readonly (readonly [string, number])[]): readonly Reaction[] {
  if (counts.length === 0) return reactions;
  const result = reactions.map((r) => ({ ...r }));
  let changed = false;
  for (const [emoji, count] of counts) {
    const found = result.find((r) => bare(r.key) === bare(emoji));
    if (found) {
      if (count > found.count) {
        found.count = count;
        changed = true;
      }
    } else {
      result.push({ key: emoji, count, own: false, senders: [] });
      changed = true;
    }
  }
  return changed ? result.sort((a, b) => b.count - a.count) : reactions;
}

/** Telegram's "Too large file" and "... Check Telegram app." notices, which open the message in Telegram instead. */
export function isTooLargeNotice(entry: Pick<EventEntry, "content" | "sender">): boolean {
  const c = entry.content;
  if (c.type !== "notice" || !/^@telegram_[^:]*:/.test(entry.sender)) return false;
  return c.body.startsWith("Too large file ") || c.body.endsWith("Check Telegram app.");
}

const POLL_NOTE = "This message is a poll. Please open WhatsApp to vote.";

/** A WhatsApp poll: the bridge brings it over as text, as votes can't be sent back. */
export function isWhatsAppPoll(entry: Pick<EventEntry, "content">): boolean {
  const c = entry.content;
  return (c.type === "text" || c.type === "notice" || c.type === "emote") && c.body.includes(POLL_NOTE);
}

/**
 * Where "Open in WhatsApp" goes, in the order to try: WhatsApp Desktop's `whatsapp://` link, then WhatsApp Web. For a
 * DM that is the person (their `wa.me` link, `waMe`); WhatsApp has no link to a group or one message.
 */
export function whatsAppTargets(waMe: string | null): string[] {
  const phone = waMe?.match(/^https:\/\/wa\.me\/(\d+)$/)?.[1];
  return phone
    ? [`whatsapp://send?phone=${phone}`, `https://web.whatsapp.com/send?phone=${phone}`]
    : ["whatsapp://", "https://web.whatsapp.com/"];
}

/** Whether a `tg://` link is safe to hand to the system. */
export const isTelegramLink = (link: string | null | undefined): link is string => !!link && link.startsWith("tg://");

// ---- Top messages ----

/** How far back Top messages looks. */
export type TopPeriod = "week" | "month" | "year" | "all";

export const TOP_PERIODS: { period: TopPeriod; label: string; days: number | null }[] = [
  { period: "week", label: "Week", days: 7 },
  { period: "month", label: "Month", days: 30 },
  { period: "year", label: "Year", days: 365 },
  { period: "all", label: "All time", days: null },
];

const DAY_MS = 24 * 60 * 60 * 1000;
export const TOP_MAX_SHOWN = 100;

/** The period's start (ms since the epoch), or null for all time. */
export function periodStart(period: TopPeriod, now = Date.now()): number | null {
  const days = TOP_PERIODS.find((p) => p.period === period)?.days ?? null;
  return days === null ? null : now - days * DAY_MS;
}

/** A message with reactions, for the Top messages list. */
export type TopMessage = {
  /** Null for a Telegram message the bridge never imported: it's listed, but can't be shown in the chat. */
  eventId: string | null;
  senderName: string;
  preview: string;
  timestamp: number;
  /** Each reaction (emoji) and how many people sent it, most first. */
  reactions: [string, number][];
  total: number;
  key: string;
  /** Opens the message in Telegram's app. */
  telegramLink?: string | null;
};

function previewOf(entry: EventEntry): string {
  const c = entry.content;
  switch (c.type) {
    case "image":
      return "📷 " + (c.caption || "Photo");
    case "video":
      return "🎥 " + (c.caption || "Video");
    case "audio":
      return c.voice ? "🎤 Voice message" : "📎 " + (c.caption || c.filename);
    case "file":
      return "📎 " + (c.caption || c.filename);
    case "sticker":
      return "Sticker";
    case "poll":
      return "📊 " + c.question;
    default:
      return entry.summary;
  }
}

const byTotalThenNewest = (a: TopMessage, b: TopMessage) => b.total - a.total || b.timestamp - a.timestamp;

/** The messages sent since `since` (ms; null for all time) that have reactions, most reactions first (newest first on a tie). */
export function rankedByReactions(entries: readonly EventEntry[], since: number | null): TopMessage[] {
  return entries
    .filter((e) => (since === null || e.timestamp >= since) && e.eventId !== null && e.reactions.length > 0)
    .map((e) => {
      const reactions = e.reactions.map((r): [string, number] => [r.key, r.count]).sort((a, b) => b[1] - a[1]);
      return {
        eventId: e.eventId,
        senderName: e.senderName,
        preview: previewOf(e),
        timestamp: e.timestamp,
        reactions,
        total: reactions.reduce((sum, [, n]) => sum + n, 0),
        key: e.eventId!,
      };
    })
    .sort(byTotalThenNewest)
    .slice(0, TOP_MAX_SHOWN);
}

/**
 * `ranked` (from the reactions loaded in the chat) with Telegram's counts added: a message Telegram counted is listed
 * with Telegram's numbers instead of the bridged reactions.
 */
export function withTelegramTop(ranked: readonly TopMessage[], telegram: TgTop | null): TopMessage[] {
  if (!telegram || telegram.messages.length === 0) return [...ranked];
  const fromTelegram = telegram.messages.map((m): TopMessage => ({
    eventId: m.eventId,
    senderName: m.sender,
    preview: m.hasMedia ? (m.text.trim() ? "📎 " + m.text : "📎") : m.text,
    timestamp: m.timestamp,
    reactions: m.reactions,
    total: m.total,
    key: `telegram:${m.room}:${m.telegramId}`,
    telegramLink: m.link,
  }));
  const counted = new Set(fromTelegram.flatMap((m) => (m.eventId === null ? [] : [m.eventId])));
  return [...fromTelegram, ...ranked.filter((m) => m.eventId === null || !counted.has(m.eventId))].sort(byTotalThenNewest).slice(0, TOP_MAX_SHOWN);
}

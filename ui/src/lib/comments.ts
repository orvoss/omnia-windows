// Telegram channel posts' comments, drawn like Telegram's (as kept by Nagram XF): what the bubbles, the footer under a
// post and the comments pane share. Ports of the pure parts of omnia-android's `OmniaTelegramComments`,
// `OmniaTelegramCommentMedia` and `OmniaTelegramButtons` (`withOmniaReaction`).

import type { TgComment } from "./telegram";

/** Telegram's default quick reactions, offered in a comment's menu. */
export const COMMENT_QUICK_REACTIONS = ["👍", "❤️", "🔥", "🥰", "👏", "😁", "😢"];

/** While a post's comments are open they're read again this often, like Telegram's. */
export const COMMENTS_REFRESH_MS = 15_000;

/** Bigger than this, the server won't send a comment's file: Telegram opens it. */
export const COMMENT_FILE_MAX = 50 * 1024 * 1024;

/** How many commenters' pictures the footer under a post shows. */
export const FOOTER_COMMENTERS = 3;

/** What the footer under a post says: "Leave a comment" when comments are on but there are none yet. */
export function footerLabel(count: number): string {
  if (count <= 0) return "Leave a comment";
  return count === 1 ? "1 comment" : `${count} comments`;
}

/**
 * `comment` with the user's reaction set to `emoji` (null: none), as Telegram does it: one reaction each (without
 * Premium), replacing the earlier one. Most first.
 */
export function withCommentReaction(comment: TgComment, emoji: string | null): TgComment {
  const counts = new Map(comment.reactions.map(([e, n]) => [e, n] as [string, number]));
  for (const old of comment.chosen) counts.set(old, (counts.get(old) ?? 1) - 1);
  if (emoji !== null) counts.set(emoji, (counts.get(emoji) ?? 0) + 1);
  const reactions = [...counts].filter(([, n]) => n > 0).sort((a, b) => b[1] - a[1]);
  return { ...comment, reactions, chosen: emoji === null ? [] : [emoji] };
}

/** The reaction a tap on `emoji` sets: it, or none when it's already the user's. */
export function toggledReaction(comment: Pick<TgComment, "chosen">, emoji: string): string | null {
  return comment.chosen.includes(emoji) ? null : emoji;
}

/** Whether two comments are by the same person (consecutive ones share a picture and a name, like a chat). */
export function sameSender(a: Pick<TgComment, "sender" | "senderPeer"> | undefined, b: Pick<TgComment, "sender" | "senderPeer"> | undefined): boolean {
  return !!a && !!b && a.senderPeer === b.senderPeer && a.sender === b.sender;
}

/** "0:42", "12:05". */
export function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** What a comment's media is called where it can't be shown. */
export function mediaLabel(media: string): string {
  switch (media) {
    case "photo":
      return "📷 Photo";
    case "video":
      return "🎬 Video";
    case "sticker":
      return "Sticker";
    case "voice":
      return "🎤 Voice message";
    default:
      return "📎 File";
  }
}

/** The one line a quoted comment shows: its text, else what its media is. */
export function quoteText(comment: Pick<TgComment, "text" | "media">): string {
  return comment.text.trim() || (comment.media ? mediaLabel(comment.media) : "");
}

/** How a comment's media is drawn. */
export type CommentMediaKind = "voice" | "video" | "picture" | "file" | "label" | null;

export function commentMediaKind(comment: Pick<TgComment, "media" | "hasThumb">): CommentMediaKind {
  const media = comment.media;
  if (media === "voice") return "voice";
  // A video with a preview plays in place; one without is a file row.
  if (media === "video" && comment.hasThumb) return "video";
  if (comment.hasThumb) return "picture";
  if (media === "video" || media === "file") return "file";
  return media ? "label" : null;
}

/** Whether new comments should scroll into view: only when the list was already at (or near) its end. */
export function isNearEnd(el: { scrollHeight: number; scrollTop: number; clientHeight: number }, slack = 80): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= slack;
}

/** Why a file can't be posted as a comment, or null when it can. */
export function uploadProblem(size: number, caption: string, max: number, captionMax: number): string | null {
  if (size > max) return "Files over 20 MB can't be posted from omnia. Post it in Telegram.";
  if (caption.length > captionMax) return `A caption can be at most ${captionMax} characters.`;
  return null;
}

import { describe, expect, it } from "vitest";
import type { EventEntry, Reaction } from "./core";
import {
  commentMediaLabel,
  commentsLabel,
  isTooLargeNotice,
  isWhatsAppPoll,
  periodStart,
  rankedByReactions,
  whatsAppTargets,
  withTelegramCounts,
  withTelegramTop,
  type TgTop,
  type TgTopMessage,
} from "./telegram";

const reaction = (key: string, count: number, own = false): Reaction => ({ key, count, own, senders: Array.from({ length: count }, (_, i) => `u${i}`) });

describe("Telegram's reaction counts", () => {
  it("a channel post with no Matrix reactions shows Telegram's counts, most first", () => {
    const result = withTelegramCounts([], [["❤", 3], ["👍", 12]]);
    expect(result.map((r) => [r.key, r.count])).toEqual([["👍", 12], ["❤", 3]]);
    expect(result.some((r) => r.own)).toBe(false);
  });

  it("Matrix's reactions keep their senders and take the larger count", () => {
    const result = withTelegramCounts([reaction("❤️", 2, true)], [["❤", 5]]);
    expect(result).toHaveLength(1);
    expect(result[0]).toMatchObject({ key: "❤️", count: 5, own: true });
    expect(result[0].senders).toHaveLength(2);
  });

  it("reactions Telegram has no larger count for are left as they are", () => {
    const mine = [reaction("👍", 4)];
    expect(withTelegramCounts(mine, [["👍", 2]])).toBe(mine);
    expect(withTelegramCounts(mine, [])).toBe(mine);
  });
});

describe("notices and polls", () => {
  const notice = (body: string, sender = "@telegram_5:x") => ({ sender, content: { type: "notice" as const, body, html: null } });
  it("Telegram's too large file notices", () => {
    expect(isTooLargeNotice(notice("Too large file cat.mp4 (80 MiB)"))).toBe(true);
    expect(isTooLargeNotice(notice("Failed to transfer media. Check Telegram app."))).toBe(true);
    expect(isTooLargeNotice(notice("Hello"))).toBe(false);
    expect(isTooLargeNotice(notice("Too large file cat.mp4", "@whatsapp_61400000000:x"))).toBe(false);
  });

  it("WhatsApp polls are the bridge's text with its note", () => {
    const text = (body: string) => ({ content: { type: "text" as const, body, html: null } });
    expect(isWhatsAppPoll(text("Lunch?\n1. Pizza\nThis message is a poll. Please open WhatsApp to vote."))).toBe(true);
    expect(isWhatsAppPoll(text("a poll about lunch"))).toBe(false);
  });

  it("WhatsApp opens at the person for a DM, else WhatsApp itself, with the web as the fallback", () => {
    expect(whatsAppTargets("https://wa.me/61400000000")).toEqual(["whatsapp://send?phone=61400000000", "https://web.whatsapp.com/send?phone=61400000000"]);
    expect(whatsAppTargets(null)).toEqual(["whatsapp://", "https://web.whatsapp.com/"]);
    expect(whatsAppTargets("https://evil.example/x")).toEqual(["whatsapp://", "https://web.whatsapp.com/"]);
  });
});

describe("top messages", () => {
  const event = (id: string, timestamp: number, reactions: Reaction[]): EventEntry =>
    ({ kind: "event", id, eventId: `$${id}`, senderName: "Ana", timestamp, summary: `message ${id}`, reactions, content: { type: "text", body: id, html: null } }) as unknown as EventEntry;

  it("messages are ranked by their number of reactions, newest first on a tie", () => {
    const ranked = rankedByReactions(
      [
        event("a", 10, [reaction("👍", 2)]),
        event("b", 20, [reaction("😂", 3), reaction("👍", 2)]),
        event("c", 30, []),
        event("d", 40, [reaction("❤️", 2)]),
      ],
      0,
    );
    expect(ranked.map((m) => m.eventId)).toEqual(["$b", "$d", "$a"]);
    expect(ranked[0].total).toBe(5);
    expect(ranked[0].reactions).toEqual([["😂", 3], ["👍", 2]]);
    expect(ranked[0].preview).toBe("message b");
  });

  it("messages before the period are left out", () => {
    const ranked = rankedByReactions([event("old", 5, [reaction("👍", 9)]), event("new", 50, [reaction("👍", 1)])], 10);
    expect(ranked.map((m) => m.eventId)).toEqual(["$new"]);
    expect(rankedByReactions([], 0)).toEqual([]);
    expect(rankedByReactions([event("old", 5, [reaction("👍", 9)])], null)).toHaveLength(1);
  });

  const tgMessage = (id: number, eventId: string | null, total: number): TgTopMessage => ({
    room: "!tg:server", telegramId: id, eventId, sender: "Channel", link: null, text: `post ${id}`, hasMedia: false, timestamp: id, reactions: [["👍", total]], total,
  });

  it("Telegram's counts replace the bridged reactions and add messages that weren't imported", () => {
    const ranked = rankedByReactions([event("a", 10, [reaction("👍", 2)]), event("b", 20, [reaction("👍", 1)])], 0);
    const top: TgTop = { telegramRooms: ["!tg:server"], messages: [tgMessage(1, "$a", 50), tgMessage(2, null, 7)] };
    const merged = withTelegramTop(ranked, top);
    expect(merged.map((m) => m.eventId)).toEqual(["$a", null, "$b"]);
    expect(merged[0].total).toBe(50);
    expect(merged[1].key).toBe("telegram:!tg:server:2");
    expect(withTelegramTop(ranked, null)).toEqual(ranked);
  });

  it("periods start a week, month or year back; all time has no start", () => {
    const now = 1_000_000_000_000;
    expect(periodStart("week", now)).toBe(now - 7 * 86_400_000);
    expect(periodStart("year", now)).toBe(now - 365 * 86_400_000);
    expect(periodStart("all", now)).toBeNull();
  });
});

describe("comments", () => {
  it("counts and labels like Telegram", () => {
    expect(commentsLabel(1)).toBe("1 comment");
    expect(commentsLabel(12)).toBe("12 comments");
    expect(commentMediaLabel("photo")).toBe("📷 Photo (open in Telegram)");
    expect(commentMediaLabel("sticker")).toBe("Sticker");
    expect(commentMediaLabel("gif")).toBe("📎 File (open in Telegram)");
  });
});

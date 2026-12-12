import { describe, expect, it } from "vitest";
import { isTelegramChatLink, planTelegramLink, telegramAppLink, telegramLinkNamesMessage } from "./telegramLinks";

// omnia-android's OmniaTelegramLinkTest.
describe("Telegram links", () => {
  it("recognises chat links", () => {
    for (const link of [
      "https://t.me/durov",
      "t.me/durov/123",
      "http://www.telegram.me/s/durov",
      "https://telegram.dog/c/12345/6",
      "https://T.ME/+AbCdEf",
      "tg://resolve?domain=durov&post=4",
      "tg://privatepost?channel=1&post=2",
    ]) {
      expect(isTelegramChatLink(link), link).toBe(true);
    }
    for (const link of [
      "https://t.me/",
      "https://t.me",
      "https://example.com/t.me/durov",
      "https://nott.me/durov",
      "tg://settings",
      "https://matrix.to/#/!room:server",
    ]) {
      expect(isTelegramChatLink(link), link).toBe(false);
    }
  });

  it("tells links to one message from links to a chat", () => {
    for (const link of [
      "t.me/durov/123",
      "https://t.me/s/durov/123",
      "https://t.me/c/12345/6",
      "https://t.me/c/12345/100/6",
      "https://t.me/somegroup/100/6",
      "https://t.me/durov/123?comment=456",
      "https://t.me/c/12345/6?thread=5",
      "tg://resolve?domain=durov&post=4",
      "tg://privatepost?channel=1&post=2",
    ]) {
      expect(telegramLinkNamesMessage(link), link).toBe(true);
    }
    for (const link of [
      "https://t.me/durov",
      "https://t.me/c/12345",
      "https://T.ME/+AbCdEf",
      "https://t.me/joinchat/123",
      "tg://resolve?domain=durov",
    ]) {
      expect(telegramLinkNamesMessage(link), link).toBe(false);
    }
  });

  it("makes the link Telegram's app opens", () => {
    expect(telegramAppLink("https://t.me/durov")).toBe("tg://resolve?domain=durov");
    expect(telegramAppLink("https://t.me/durov/123")).toBe("tg://resolve?domain=durov&post=123");
    expect(telegramAppLink("https://t.me/durov/123?comment=456")).toBe("tg://resolve?domain=durov&post=123&comment=456");
    expect(telegramAppLink("https://t.me/somegroup/100/6")).toBe("tg://resolve?domain=somegroup&post=6&thread=100");
    expect(telegramAppLink("https://t.me/c/12345/6")).toBe("tg://privatepost?channel=12345&post=6");
    expect(telegramAppLink("https://t.me/c/12345/100/6")).toBe("tg://privatepost?channel=12345&post=6&thread=100");
    expect(telegramAppLink("https://t.me/+AbCdEf")).toBe("tg://join?invite=AbCdEf");
    expect(telegramAppLink("https://t.me/joinchat/AbC")).toBe("tg://join?invite=AbC");
    expect(telegramAppLink("tg://resolve?domain=durov&post=4")).toBe("tg://resolve?domain=durov&post=4");
  });

  it("opens a bridged chat or post in omnia", () => {
    const chat = planTelegramLink("https://t.me/durov", { room: "!a:b.c", eventId: null });
    expect(chat.steps).toEqual(["omnia", "app"]);
    expect(chat.permalink).toBe("https://matrix.to/#/!a:b.c");
    const post = planTelegramLink("https://t.me/durov/5", { room: "!a:b.c", eventId: "$e" });
    expect(post.steps[0]).toBe("omnia");
    expect(post.permalink).toBe("https://matrix.to/#/!a:b.c/$e");
  });

  it("opens a message omnia doesn't have in Telegram first, and the chat only when that fails", () => {
    const plan = planTelegramLink("https://t.me/somegroup/100/6", { room: "!a:b.c", eventId: null });
    expect(plan.steps).toEqual(["app", "omnia"]);
    expect(plan.appLink).toBe("tg://resolve?domain=somegroup&post=6&thread=100");
  });

  it("opens a chat omnia hasn't bridged in Telegram, else the browser", () => {
    expect(planTelegramLink("https://t.me/durov", { room: null, eventId: null }).steps).toEqual(["app", "browser"]);
    expect(planTelegramLink("https://t.me/durov", null).steps).toEqual(["app", "browser"]);
  });
});

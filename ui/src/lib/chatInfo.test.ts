import { describe, expect, it } from "vitest";
import type { MemberInfo } from "./core";
import { isBridged, leaveText, openInApps, subtitleOf, withoutBridgeBots } from "./chatInfo";

const member = (userId: string, bridgeBot = false): MemberInfo => ({ userId, name: userId, avatar: null, role: "member", powerLevel: 0, bridgeBot, invited: false });

describe("chat details of a bridged chat", () => {
  it("the subtitle is the networks and the identifier", () => {
    expect(subtitleOf(["whatsapp"], "+61400123456")).toBe("WhatsApp · +61400123456");
    expect(subtitleOf(["whatsapp"], null)).toBe("WhatsApp");
    expect(subtitleOf(["meta", "telegram"], null)).toBe("Messenger, Telegram");
    expect(subtitleOf([], "+61")).toBeNull();
  });

  it("bridge bots are left out of the people", () => {
    const me = member("@alice:example.com");
    const bot = member("@telegrambot:example.com", true);
    const ghost = member("@telegram_123:example.com");
    expect(withoutBridgeBots([me, bot, ghost])).toEqual([me, ghost]);
  });

  it("a chat is bridged when it has a network, its own or a merged one", () => {
    expect(isBridged({ network: "signal", mergedNetworks: [] })).toBe(true);
    expect(isBridged({ network: null, mergedNetworks: ["telegram"] })).toBe(true);
    expect(isBridged({ network: null, mergedNetworks: [] })).toBe(false);
  });

  it("each network's app shows once", () => {
    const wa = { network: "whatsapp" as const, link: "https://wa.me/1" };
    const tg = { network: "telegram" as const, link: "https://web.telegram.org/" };
    expect(openInApps([wa, null, tg, { ...wa, link: "https://wa.me/2" }])).toEqual([wa, tg]);
  });

  it("leaving says it only leaves omnia when the chat is bridged", () => {
    expect(leaveText(["whatsapp"])).toBe("This only leaves the chat in omnia, not on WhatsApp.");
    expect(leaveText(["whatsapp", "signal"])).toBe("This only leaves the chat in omnia, not on WhatsApp, Signal.");
    expect(leaveText([])).toBe("You'll stop getting its messages.");
  });
});

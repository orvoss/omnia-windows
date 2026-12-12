import { describe, expect, it } from "vitest";
import {
  BURST_WINDOW_MS,
  burstStyleOf,
  claimBurst,
  googleEmojiNames,
  googleEmojiUrl,
  isFresh,
  particlesFor,
  releaseBurst,
} from "./reactionBurst";

describe("burstStyleOf", () => {
  it("gives each kind of emoji its own animation", () => {
    expect(burstStyleOf("❤️")).toBe("love");
    expect(burstStyleOf("❤")).toBe("love");
    expect(burstStyleOf("😂")).toBe("laugh");
    expect(burstStyleOf("😮")).toBe("wow");
    expect(burstStyleOf("😢")).toBe("sad");
    expect(burstStyleOf("😡")).toBe("angry");
    expect(burstStyleOf("🔥")).toBe("fire");
    expect(burstStyleOf("🎉")).toBe("party");
    expect(burstStyleOf("🦄")).toBe("pop");
    expect(burstStyleOf("not an emoji")).toBe("pop");
  });

  it("ignores skin tones", () => {
    expect(burstStyleOf("👍🏽")).toBe("approve");
    expect(burstStyleOf("👏🏻")).toBe("approve");
  });
});

describe("claimBurst", () => {
  it("plays a reaction once, per emoji and sender", () => {
    const reaction = { key: "👍", sender: "@alice:example.org" };
    expect(claimBurst("$burst-test", reaction)).toBe(true);
    expect(claimBurst("$burst-test", reaction)).toBe(false);
    expect(claimBurst("$burst-test", { ...reaction, sender: "@bob:example.org" })).toBe(true);
  });

  it("is not restarted by the server's copy of your own reaction, which has another timestamp", () => {
    expect(claimBurst("$echo", { key: "❤️", sender: "@me:example.org" })).toBe(true);
    // The echo is keyed without the time, so the server's copy is the same reaction.
    expect(claimBurst("$echo", { key: "❤️", sender: "@me:example.org" })).toBe(false);
  });

  it("lets a reaction stopped before it finished play again", () => {
    const reaction = { key: "🔥", sender: "@alice:example.org" };
    expect(claimBurst("$stopped", reaction)).toBe(true);
    releaseBurst("$stopped", reaction);
    expect(claimBurst("$stopped", reaction)).toBe(true);
  });
});

describe("isFresh", () => {
  it("plays reactions under two minutes old", () => {
    const now = 10_000_000;
    expect(isFresh({ timestamp: now - 1000 }, now)).toBe(true);
    expect(isFresh({ timestamp: now - BURST_WINDOW_MS }, now)).toBe(true);
    expect(isFresh({ timestamp: now - BURST_WINDOW_MS - 1 }, now)).toBe(false);
  });
});

describe("Google's animated emoji", () => {
  it("names files as Noto does, with and without the emoji selector", () => {
    expect(googleEmojiNames("😂")).toEqual(["1f602", "1f602_fe0f"]);
    expect(googleEmojiNames("❤️")).toEqual(["2764", "2764_fe0f"]);
    expect(googleEmojiNames("❤‍🔥")).toEqual(["2764_200d_1f525", "2764_fe0f_200d_1f525"]);
  });

  it("doesn't change the name for skin tones", () => {
    expect(googleEmojiNames("👍🏽")).toEqual(googleEmojiNames("👍"));
  });

  it("has a URL only for the emoji Google has", () => {
    expect(googleEmojiUrl("😂")).toBe("https://fonts.gstatic.com/s/e/notoemoji/latest/1f602/512.webp");
    expect(googleEmojiUrl("❤️")).toBe("https://fonts.gstatic.com/s/e/notoemoji/latest/2764/512.webp");
    expect(googleEmojiUrl("💢")).toBeNull();
    expect(googleEmojiUrl("🦄")).toBeNull();
  });
});

describe("particlesFor", () => {
  it("makes the same particles for the same seed, and a number per kind", () => {
    expect(particlesFor("party", 7)).toEqual(particlesFor("party", 7));
    expect(particlesFor("party", 7)).toHaveLength(26);
    expect(particlesFor("love", 7)).toHaveLength(7);
  });

  it("makes hearts rise and tears fall", () => {
    expect(particlesFor("love", 1).every((p) => p.dy < 0)).toBe(true);
    expect(particlesFor("sad", 1).every((p) => p.dy > 0)).toBe(true);
  });
});

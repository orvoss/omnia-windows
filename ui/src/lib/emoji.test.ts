import { describe, expect, it } from "vitest";
import { EMOJI_GROUPS, allowedFilter, recentEmoji, rememberEmoji, saveTone, savedTone, searchEmoji, withTone } from "./emoji";

const all = EMOJI_GROUPS.flatMap((g) => g.items);
const memory = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};

describe("emoji data", () => {
  it("has the nine categories with the usual emoji", () => {
    expect(EMOJI_GROUPS).toHaveLength(9);
    expect(all.length).toBeGreaterThan(1500);
    expect(all.find((e) => e.emoji === "😂")?.name).toBe("face with tears of joy");
  });

  it("finds emoji by name and keyword, best match first", () => {
    expect(searchEmoji(all, "thumbs up")[0].emoji).toBe("👍");
    expect(searchEmoji(all, "grin").map((e) => e.emoji)).toContain("😀");
    expect(searchEmoji(all, "zzzzqq")).toEqual([]);
    expect(searchEmoji(all, "  ")).toEqual([]);
  });

  it("applies skin tones only where they exist", () => {
    const wave = all.find((e) => e.emoji === "👋")!;
    expect(withTone(wave, 0)).toBe("👋");
    expect(withTone(wave, 5)).toBe("👋🏿");
    const heart = all.find((e) => e.emoji === "❤️")!;
    expect(withTone(heart, 3)).toBe("❤️");
  });

  it("matches allowed reactions ignoring variation selectors", () => {
    const ok = allowedFilter(["❤", "👍"]);
    expect(ok("❤️")).toBe(true);
    expect(ok("😂")).toBe(false);
    expect(allowedFilter(null)("😂")).toBe(true);
  });

  it("remembers recent emoji newest first and the skin tone", () => {
    const store = memory();
    rememberEmoji("😂", store);
    rememberEmoji("👍", store);
    expect(rememberEmoji("😂", store)).toEqual(["😂", "👍"]);
    expect(recentEmoji(store)).toEqual(["😂", "👍"]);
    expect(savedTone(store)).toBe(0);
    saveTone(3, store);
    expect(savedTone(store)).toBe(3);
    expect(recentEmoji(null)).toEqual([]);
  });
});

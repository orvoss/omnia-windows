import { describe, expect, it } from "vitest";
import { gifColumns, gifCustomerId, gifLocale, isGifMedia, type Gif } from "./gifs";

const gif = (id: string, width: number, height: number): Gif => ({ id, title: id, preview: "", send: "", width, height, placeholder: null });

describe("gifs", () => {
  it("keeps one customer id", () => {
    const map = new Map<string, string>();
    const store = { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => void map.set(k, v) };
    const first = gifCustomerId(store);
    expect(first).toMatch(/^[0-9a-f-]{36}$/);
    expect(gifCustomerId(store)).toBe(first);
    expect(gifCustomerId(null)).not.toBe("");
  });

  it("takes the country from the language", () => {
    expect(gifLocale("en-AU")).toBe("au");
    expect(gifLocale("en")).toBeNull();
    expect(gifLocale("zh-Hans-CN")).toBeNull();
  });

  it("fills the shortest column", () => {
    const columns = gifColumns([gif("tall", 100, 300), gif("a", 100, 100), gif("b", 100, 100), gif("c", 100, 100)], 2);
    expect(columns.map((c) => c.map((g) => g.id))).toEqual([["tall"], ["a", "b", "c"]]);
  });

  it("recognises GIF images by MIME type or filename", () => {
    expect(isGifMedia("image/gif", "cat.png")).toBe(true);
    expect(isGifMedia("IMAGE/GIF", null)).toBe(true);
    expect(isGifMedia(null, "dance.GIF")).toBe(true);
    expect(isGifMedia("image/png", "photo.png")).toBe(false);
    expect(isGifMedia(null, "gift.png")).toBe(false);
  });
});

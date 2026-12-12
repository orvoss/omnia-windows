import { beforeEach, describe, expect, it, vi } from "vitest";

const changeSettings = vi.hoisted(() => vi.fn(() => Promise.resolve()));
const chatThemesNow = vi.hoisted(() => ({ rooms: {} as Record<string, { color: string; wallpaper?: string | null; dim?: number | null }> }));
vi.mock("./core", () => ({ core: { changeSettings } }));
vi.mock("./session", () => ({
  session: { settings: { get chat_themes() { return chatThemesNow; } }, openRoomId: () => null },
}));

import { PRESETS, clampDim, hexOf, normalizeHexColor, paletteFor, paletteTokens, parseSeed, seedOfPixels, setChatPhotoDim } from "./chatTheme";

const luminance = (hex: string) => {
  const v = parseInt(hex.slice(1), 16);
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel((v >> 16) & 255) + 0.7152 * channel((v >> 8) & 255) + 0.0722 * channel(v & 255);
};
const argb = (hex: string) => parseSeed(hex)!;
const red = (hex: string) => parseInt(hex.slice(1, 3), 16);
const green = (hex: string) => parseInt(hex.slice(3, 5), 16);
const blue = (hex: string) => parseInt(hex.slice(5, 7), 16);

describe("chat theme colours", () => {
  it("reads and writes #RRGGBB", () => {
    expect(parseSeed("#1A73E8")).toBe(0xff1a73e8);
    expect(parseSeed("1a73e8")).toBe(0xff1a73e8);
    expect(parseSeed("#1A73E8FF")).toBeNull();
    expect(parseSeed("blue")).toBeNull();
    expect(hexOf(0xff1a73e8)).toBe("#1A73E8");
    expect(hexOf(0xff00000f)).toBe("#00000F");
  });

  it("has Google Messages' nine presets", () => {
    expect(PRESETS.map((p) => p.color)).toEqual(["#1A73E8", "#00897B", "#1E8E3E", "#F9AB00", "#E8710A", "#D93025", "#E52592", "#9334E6", "#5F6368"]);
  });

  it("gives a photo's theme its most striking colour", () => {
    // Mostly dull grey, with a patch of strong red.
    const pixels = Array.from({ length: 4000 }, (_, i) => (i < 800 ? argb("#D32F2F") : argb("#808080")));
    const seed = seedOfPixels(pixels);
    expect(red(seed)).toBeGreaterThan(blue(seed));
    expect(red(seed)).toBeGreaterThan(green(seed));
  });

  it("gives a black and white photo the first preset", () => {
    const pixels = Array.from({ length: 1000 }, (_, i) => (i % 2 === 0 ? argb("#000000") : argb("#FFFFFF")));
    expect(seedOfPixels(pixels)).toBe(PRESETS[0].color);
    expect(seedOfPixels([])).toBe(PRESETS[0].color);
  });

  it("gives every preset white text on your bubbles and readable text on others'", () => {
    for (const { color } of PRESETS) {
      const light = paletteFor(color, false)!;
      const dark = paletteFor(color, true)!;
      expect(luminance(light.myBubble)).toBeLessThan(0.5);
      expect(luminance(dark.myBubble)).toBeLessThan(0.5);
      // Light mode's text is dark, dark mode's light: others' bubbles must be the opposite.
      expect(luminance(light.otherBubble)).toBeGreaterThan(0.5);
      expect(luminance(dark.otherBubble)).toBeLessThan(0.5);
      expect(light.myBubble).not.toBe(dark.otherBubble);
    }
  });

  it("makes the palette from Material You's SchemeContent tones", () => {
    // Blue 1A73E8: your bubbles are the primary palette's tone 40 in both modes.
    const light = paletteFor("#1A73E8", false)!;
    const dark = paletteFor("#1A73E8", true)!;
    expect(light.myBubble).toBe(dark.myBubble);
    expect(light.accent).toBe(light.myBubble);
    expect(dark.accent).not.toBe(dark.myBubble);
    expect(luminance(light.background)).toBeGreaterThan(0.8);
    expect(luminance(dark.background)).toBeLessThan(0.01);
    expect(paletteFor("nonsense", false)).toBeNull();
  });

  it("sets the page's tokens from a palette", () => {
    const palette = paletteFor("#D93025", true)!;
    const tokens = paletteTokens(palette, true, false);
    expect(tokens["--bubble-own"]).toBe(palette.myBubble);
    expect(tokens["--canvas"]).toBe(palette.background);
    expect(tokens["--on-bubble-own"]).toBe("#ffffff");
    expect(tokens["--accent"]).toBe(palette.accent);
  });

  it("sets the photo's dim only for a chat with a photo", () => {
    const palette = paletteFor("#D93025", true)!;
    expect(paletteTokens(palette, true, false, 0.3)["--chat-photo-dim"]).toBeUndefined();
    expect(paletteTokens(palette, true, true, 0.3)["--chat-photo-dim"]).toBe("0.3");
    expect(paletteTokens(palette, true, true)["--chat-photo-dim"]).toBe("0");
    expect(paletteTokens(palette, true, true, 0.9)["--chat-photo-dim"]).toBe("0.6");
  });
});

describe("photo dim", () => {
  it("is kept from 0 to 0.6", () => {
    expect(clampDim(0.3)).toBe(0.3);
    expect(clampDim(0.6)).toBe(0.6);
    expect(clampDim(0.95)).toBe(0.6);
    expect(clampDim(-1)).toBe(0);
    expect(clampDim(0)).toBe(0);
    expect(clampDim(NaN)).toBe(0);
    expect(clampDim(Infinity)).toBe(0);
    expect(clampDim(null)).toBe(0);
    expect(clampDim(undefined)).toBe(0);
    expect(clampDim(0.333)).toBe(0.33);
  });

  describe("saved for the chat", () => {
    const room = "!a:example.com";
    beforeEach(() => {
      changeSettings.mockClear();
      chatThemesNow.rooms = {};
    });

    it("keeps the chat's colour and photo", async () => {
      chatThemesNow.rooms[room] = { color: "#1A73E8", wallpaper: "mxc://example.com/abc", dim: 0.1 };
      await setChatPhotoDim(room, 0.35);
      expect(changeSettings).toHaveBeenCalledWith({ type: "setChatTheme", room, color: "#1A73E8", wallpaper: "mxc://example.com/abc", dim: 0.35 });
      await setChatPhotoDim(room, 2);
      expect(changeSettings).toHaveBeenLastCalledWith(expect.objectContaining({ dim: 0.6 }));
      await setChatPhotoDim(room, 0);
      expect(changeSettings).toHaveBeenLastCalledWith(expect.objectContaining({ dim: null }));
    });

    it("does nothing without a photo", async () => {
      chatThemesNow.rooms[room] = { color: "#1A73E8" };
      await setChatPhotoDim(room, 0.3);
      await setChatPhotoDim("!other:example.com", 0.3);
      expect(changeSettings).not.toHaveBeenCalled();
    });
  });
});

describe("custom colours", () => {
  it("are six hex digits, in uppercase with a #", () => {
    expect(normalizeHexColor("#1a73e8")).toBe("#1A73E8");
    expect(normalizeHexColor("1a73e8")).toBe("#1A73E8");
    expect(normalizeHexColor("  #AbCdEf ")).toBe("#ABCDEF");
    expect(normalizeHexColor("#1A73E8FF")).toBeNull();
    expect(normalizeHexColor("#abc")).toBeNull();
    expect(normalizeHexColor("#GGGGGG")).toBeNull();
    expect(normalizeHexColor("")).toBeNull();
  });
});

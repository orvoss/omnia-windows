import { describe, expect, it } from "vitest";
import { DEFAULT_APPEARANCE, contentOn, isLight, pageTokens, parseArgb, parseTyped, shownHex, tokenOverrides } from "./appearance";
import { DRACULA_PYCHARM } from "./vscode-theme";

describe("appearance", () => {
  it("reads stored colours and typed ones like the phone", () => {
    expect(parseArgb("#FF7B5CF5")).toEqual({ a: 255, r: 0x7b, g: 0x5c, b: 0xf5 });
    expect(parseArgb("#7B5CF5")).toBeNull();
    expect(parseArgb(null)).toBeNull();
    expect(parseTyped(" #8b5cf6 ")).toBe("#FF8B5CF6");
    expect(parseTyped("808B5CF6")).toBe("#808B5CF6");
    expect(parseTyped("#8B5CF")).toBeNull();
    expect(parseTyped("purple")).toBeNull();
    expect(shownHex("#FF8B5CF6")).toBe("#8B5CF6");
  });

  it("keeps omnia's colours when nothing was picked", () => {
    expect(tokenOverrides(DEFAULT_APPEARANCE, false)).toEqual({});
    expect(tokenOverrides(DEFAULT_APPEARANCE, true)).toEqual({});
  });

  it("works the accent's shades out from it, and your bubbles follow it", () => {
    const t = tokenOverrides({ ...DEFAULT_APPEARANCE, accent: "#FF0A84FF" }, false);
    expect(t["--accent"]).toBe("rgb(10, 132, 255)");
    // Away from the dark background: towards white.
    expect(t["--accent-hover"]).toBe("rgb(35, 144, 255)");
    expect(t["--selected"]).toBe("rgba(10, 132, 255, 0.251)");
    expect(t["--bubble-own"]).toBe("rgb(10, 132, 255)");
    expect(t["--on-bubble-own"]).toBe("#ffffff");
    const light = tokenOverrides({ ...DEFAULT_APPEARANCE, accent: "#FF0A84FF" }, true);
    expect(light["--accent-hover"]).toBe("rgb(9, 119, 230)");
  });

  it("uses the bubble colour picked over the accent, with text that reads on it", () => {
    const t = tokenOverrides({ ...DEFAULT_APPEARANCE, accent: "#FF0A84FF", myBubble: "#FFFDE68A", otherBubble: "#FFE5E5EA" }, false);
    expect(t["--bubble-own"]).toBe("rgb(253, 230, 138)");
    expect(t["--on-bubble-own"]).toBe("#000000");
    expect(t["--bubble-other"]).toBe("rgb(229, 229, 234)");
    expect(t["--on-bubble-other"]).toBe("#000000");
    expect(contentOn("#FF262628")).toBe("#ffffff");
  });

  it("uses the background of the theme showing", () => {
    const a = { ...DEFAULT_APPEARANCE, darkBackground: "#FF121212", lightBackground: "#FFF2F2F7" };
    expect(tokenOverrides(a, false)["--canvas"]).toBe("rgb(18, 18, 18)");
    expect(tokenOverrides(a, true)["--canvas"]).toBe("rgb(242, 242, 247)");
  });

  it("follows the computer only when asked to", () => {
    expect(isLight("system", false)).toBe(true);
    expect(isLight("system", true)).toBe(false);
    expect(isLight("dark", false)).toBe(false);
    expect(isLight("light", true)).toBe(true);
    // A theme with one mode sets it; one with a dark half follows the mode picked.
    const oneMode = { name: "D", type: "dark" as const, colors: {} };
    expect(isLight("light", false, oneMode)).toBe(false);
    const both = { name: "B", type: "light" as const, colors: { "editor.background": "#FFFFFF" }, dark: { colors: { "editor.background": "#101010" } } };
    expect(isLight("light", false, both)).toBe(true);
    expect(isLight("system", true, both)).toBe(false);
    const dark = pageTokens({ ...DEFAULT_APPEARANCE, theme: both }, false);
    const light = pageTokens({ ...DEFAULT_APPEARANCE, theme: both }, true);
    expect(dark["--canvas"]).not.toEqual(light["--canvas"]);
  });
  it("puts a VS Code theme's colours first, the picked ones over them, and lets the theme set the mode", () => {
    const themed = { ...DEFAULT_APPEARANCE, theme: DRACULA_PYCHARM };
    expect(isLight("light", false, DRACULA_PYCHARM)).toBe(false);
    expect(isLight("dark", true, { ...DRACULA_PYCHARM, type: "light" })).toBe(true);
    const tokens = pageTokens(themed, false);
    expect(tokens["--canvas"]).toBe("#21222c");
    expect(tokens["--accent"]).toBe("#bd93f9");
    const picked = pageTokens({ ...themed, accent: "#FF00FF00", darkBackground: "#FF101010" }, false);
    expect(picked["--accent"]).toBe("rgb(0, 255, 0)");
    expect(picked["--canvas"]).toBe("rgb(16, 16, 16)");
    expect(picked["--sidebar"]).toBe("#2b2340");
    expect(pageTokens(DEFAULT_APPEARANCE, false)).toEqual({});
  });
});

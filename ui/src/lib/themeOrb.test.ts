import { describe, expect, it } from "vitest";
import { DEFAULT_APPEARANCE } from "./appearance";
import { omniaOrbs, orbBackground, themeOrb } from "./themeOrb";
import { BUILT_IN_THEMES } from "./vscode-theme";

describe("theme orbs", () => {
  it("shows omnia's own colours in light and dark", () => {
    const [light, dark] = omniaOrbs();
    expect(light.dark).toBe(false);
    expect(dark.dark).toBe(true);
    expect(light.canvas).toBe("#ffffff");
    expect(dark.canvas).toBe("#0b0b10");
    expect(light.accent).not.toBe(dark.accent);
  });

  it("follows the accent and backgrounds picked", () => {
    const [light, dark] = omniaOrbs({ ...DEFAULT_APPEARANCE, accent: "#FFEF4444", lightBackground: "#FFF5F3FF", darkBackground: "#FF101826" });
    expect(light.accent).toBe("rgb(239, 68, 68)");
    expect(dark.accent).toBe("rgb(239, 68, 68)");
    expect(light.canvas).toBe("rgb(245, 243, 255)");
    expect(dark.canvas).toBe("rgb(16, 24, 38)");
  });

  it("shows a VS Code theme's background and accent, in its own mode", () => {
    const theme = BUILT_IN_THEMES[0];
    const orb = themeOrb(theme);
    expect(orb.dark).toBe(theme.type !== "light");
    expect(orb.canvas).toMatch(/^#[0-9a-f]{6}$/);
    expect(orb.accent).toMatch(/^#[0-9a-f]{6}$/);
    expect(orb.tint).not.toBe(orb.accent);
  });

  it("draws a shaded sphere: the canvas last, the accent pooling in it", () => {
    const css = orbBackground({ canvas: "rgb(1, 2, 3)", accent: "rgb(9, 9, 9)", tint: "rgb(5, 5, 5)", dark: true });
    expect(css.endsWith("rgb(1, 2, 3)")).toBe(true);
    expect(css).toContain("rgb(9, 9, 9), transparent 62%");
    expect(css).toContain("rgba(255, 255, 255, 0.28)");
    expect(orbBackground({ canvas: "#fff", accent: "#000", tint: "#888", dark: false })).toContain("rgba(255, 255, 255, 0.75)");
  });
});

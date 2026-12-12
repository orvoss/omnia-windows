// The colours of a theme card's orb (omnia-android's `OmniaThemePicker` `OrbColors`): a theme's background, its accent
// and a third colour for depth, drawn as a shaded sphere.

import { DEFAULT_APPEARANCE, parseArgb, type Appearance } from "./appearance";
import { contrast, cssColor, themeRoles, type Rgba, type VsCodeTheme } from "./vscode-theme";

export type Orb = { canvas: string; accent: string; tint: string; dark: boolean };

/** A VS Code theme as an orb: its background, accent, and the first of its link, sidebar and widget colours that stands out
 * from the background (and isn't the accent), else the other bubble's. */
export function themeOrb(theme: VsCodeTheme): Orb {
  const roles = themeRoles(theme);
  const same = (a: Rgba, b: Rgba) => a.r === b.r && a.g === b.g && a.b === b.b;
  const tint = [roles.link, roles.sidebar, roles.widget].find((c) => contrast(c, roles.canvas) >= 1.3 && !same(c, roles.accent)) ?? roles.otherBubble;
  return { canvas: cssColor(roles.canvas), accent: cssColor(roles.accent), tint: cssColor(tint), dark: theme.type !== "light" };
}

// omnia's own colours (theme/tokens.css) in each mode.
const OMNIA = {
  light: { canvas: "#ffffff", accent: "#7a47f1", tint: "#f0f2f5" },
  dark: { canvas: "#0b0b10", accent: "#9171f9", tint: "#1b1b23" },
};

/** omnia's own colours, light and dark, with the accent and backgrounds picked in Colours and chat style. */
export function omniaOrbs(appearance: Appearance = DEFAULT_APPEARANCE): [Orb, Orb] {
  const pick = (picked: string | null, fallback: string) => {
    const c = parseArgb(picked);
    return c ? `rgb(${c.r}, ${c.g}, ${c.b})` : fallback;
  };
  return [
    { canvas: pick(appearance.lightBackground, OMNIA.light.canvas), accent: pick(appearance.accent, OMNIA.light.accent), tint: OMNIA.light.tint, dark: false },
    { canvas: pick(appearance.darkBackground, OMNIA.dark.canvas), accent: pick(appearance.accent, OMNIA.dark.accent), tint: OMNIA.dark.tint, dark: true },
  ];
}

/** The orb as a CSS background: the canvas lit from the top left, the accent pooling at the bottom right, the third colour
 * glowing at the top right. */
export function orbBackground(orb: Orb): string {
  const shine = orb.dark ? "rgba(255, 255, 255, 0.28)" : "rgba(255, 255, 255, 0.75)";
  return [
    `radial-gradient(circle at 30% 25%, ${shine}, transparent 50%)`,
    `radial-gradient(circle at 85% 20%, color-mix(in srgb, ${orb.tint} 85%, transparent), transparent 45%)`,
    `radial-gradient(circle at 72% 78%, ${orb.accent}, transparent 62%)`,
    orb.canvas,
  ].join(", ");
}

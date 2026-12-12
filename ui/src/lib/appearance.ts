// The colours and chat style (synced account data `appearance`, kept on this computer by the core) and the theme
// (this computer's). Ports what omnia-android's `OmniaColors.kt` (`withAccent`, `onOmniaBubbleColors`) and
// `ColorAliases.kt` (the bubbles) do with them: the page's colour tokens (theme/tokens.css) are overridden for every
// colour that was chosen. A VS Code colour theme (lib/vscode-theme.ts), when one is selected, sets the tokens first and
// forces its own light or dark mode (one with a light and a dark half follows the mode instead); the colours picked go
// over it, as on the phone.

import { createSignal } from "solid-js";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { forcesMode, readSyncedTheme, themeInMode, themeTokens, type VsCodeTheme } from "./vscode-theme";

/** core/src/omnia/appearance.rs `Appearance`: colours as `#AARRGGBB`, `null` for omnia's default. */
export type Appearance = {
  accent: string | null;
  myBubble: string | null;
  otherBubble: string | null;
  darkBackground: string | null;
  lightBackground: string | null;
  showMessageTimes: boolean;
  /** The selected VS Code colour theme (synced, in ACCOUNT_DATA.md's form), `null` for omnia's own colours. */
  theme: VsCodeTheme | null;
  /** Light or dark, synced so every device shows the same; `null` while no device has picked one (this computer's
   * own setting is used). */
  mode: Theme | null;
  changedAt: number;
};

export type Theme = "system" | "light" | "dark";

export const DEFAULT_APPEARANCE: Appearance = {
  accent: null,
  myBubble: null,
  otherBubble: null,
  darkBackground: null,
  lightBackground: null,
  showMessageTimes: false,
  theme: null,
  mode: null,
  changedAt: 0,
};

/** The colours Settings → Colours and chat style offers, with the phone's presets (`OmniaColorSlot`). */
export type ColorSlot = "accent" | "myBubble" | "otherBubble" | "darkBackground" | "lightBackground";

const BRIGHT = ["#8B5CF6", "#6366F1", "#0A84FF", "#0EA5E9", "#14B8A6", "#22C55E", "#EAB308", "#F97316", "#EF4444", "#EC4899", "#6B7280"];

export const SLOTS: { slot: ColorSlot; title: string; detail: string | null; presets: string[] }[] = [
  { slot: "accent", title: "Accent", detail: "Buttons, links, unread counts and the selected chat.", presets: BRIGHT },
  { slot: "myBubble", title: "Your Messages", detail: "Follows the accent until you pick one.", presets: BRIGHT },
  {
    slot: "otherBubble",
    title: "Other People's Messages",
    detail: null,
    presets: ["#262628", "#2C2C2E", "#3A3A3C", "#1F2937", "#2E1065", "#0C4A6E", "#E5E5EA", "#F2F2F7", "#EDE9FE"],
  },
  { slot: "darkBackground", title: "Dark Background", detail: null, presets: ["#000000", "#0B0B0F", "#121212", "#101826", "#17132A", "#0F1A14"] },
  { slot: "lightBackground", title: "Light Background", detail: null, presets: ["#FFFFFF", "#F7F7F8", "#F2F2F7", "#F5F3FF", "#F0F9FF", "#FFF7ED"] },
];

type Rgba = { r: number; g: number; b: number; a: number };

/** `#AARRGGBB` (as stored) to its channels, 0-255; `null` if it isn't one. */
export function parseArgb(hex: string | null | undefined): Rgba | null {
  const m = /^#?([0-9a-f]{8})$/i.exec(hex ?? "");
  if (!m) return null;
  const v = parseInt(m[1], 16);
  return { a: (v >>> 24) & 255, r: (v >>> 16) & 255, g: (v >>> 8) & 255, b: v & 255 };
}

/** What was typed for a custom colour, `#RRGGBB`, `RRGGBB` or `#AARRGGBB`, as `#AARRGGBB`; `null` if neither. Like
 * the phone's `parseOmniaHexColor`. */
export function parseTyped(text: string): string | null {
  const hex = text.trim().replace(/^#/, "");
  if (!/^([0-9a-f]{6}|[0-9a-f]{8})$/i.test(hex)) return null;
  return "#" + (hex.length === 6 ? "FF" + hex : hex).toUpperCase();
}

/** A preset (`#RRGGBB`) as stored. */
export const presetArgb = (rgb: string) => parseTyped(rgb)!;

/** `#AARRGGBB` shown as `#RRGGBB`, as the phone shows it. */
export function shownHex(argb: string): string {
  return "#" + argb.replace(/^#/, "").slice(2).toUpperCase();
}

function css(c: Rgba): string {
  if (c.a === 255) return `rgb(${c.r}, ${c.g}, ${c.b})`;
  return `rgba(${c.r}, ${c.g}, ${c.b}, ${+(c.a / 255).toFixed(3)})`;
}

const BLACK: Rgba = { r: 0, g: 0, b: 0, a: 255 };
const WHITE: Rgba = { r: 255, g: 255, b: 255, a: 255 };

function lerp(from: Rgba, to: Rgba, t: number): Rgba {
  const mix = (x: number, y: number) => Math.round(x + (y - x) * t);
  return { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: mix(from.a, to.a) };
}

/** Relative luminance (sRGB), as Compose's `Color.luminance()`. */
export function luminance(c: Rgba): number {
  const channel = (v: number) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
}

/** Black or white, whichever reads on `background` (`onOmniaBubbleColors`). */
export function contentOn(background: string): string {
  const c = parseArgb(background);
  return c && luminance(c) > 0.5 ? "#000000" : "#ffffff";
}

/**
 * The colour tokens to override for `appearance` in a light or dark theme: only those of colours that were chosen
 * (the rest stay theme/tokens.css's omnia defaults). The accent's other shades are worked out from the one colour,
 * towards the background for subtle ones and away from it for pressed ones, like the phone's `withAccent`.
 */
export function tokenOverrides(appearance: Appearance, light: boolean): Record<string, string> {
  const out: Record<string, string> = {};
  const accent = parseArgb(appearance.accent);
  if (accent) {
    const strong = light ? BLACK : WHITE;
    out["--accent"] = css(accent);
    out["--accent-hover"] = css(lerp(accent, strong, 0.1));
    out["--accent-pressed"] = css(lerp(accent, strong, 0.2));
    out["--selected"] = css({ ...accent, a: Math.round(255 * 0.25) });
    out["--badge"] = css(accent);
    out["--on-accent"] = contentOn(appearance.accent!);
  }
  // Your bubbles: the colour picked for them, else the accent picked, else omnia's purple.
  const mineHex = parseArgb(appearance.myBubble) ? appearance.myBubble : accent ? appearance.accent : null;
  if (mineHex) {
    out["--bubble-own"] = css(parseArgb(mineHex)!);
    out["--on-bubble-own"] = contentOn(mineHex);
  }
  const other = parseArgb(appearance.otherBubble);
  if (other) {
    out["--bubble-other"] = css(other);
    out["--on-bubble-other"] = contentOn(appearance.otherBubble!);
  }
  const background = parseArgb(light ? appearance.lightBackground : appearance.darkBackground);
  if (background) out["--canvas"] = css({ ...background, a: 255 });
  return out;
}

/** Whether the page is light: a one-mode VS Code theme's mode, else the theme picked, or the computer's when it follows
 * it. */
export function isLight(theme: Theme, systemDark: boolean, vsCodeTheme: VsCodeTheme | null = null): boolean {
  if (vsCodeTheme && forcesMode(vsCodeTheme)) return vsCodeTheme.type === "light";
  return theme === "light" || (theme === "system" && !systemDark);
}

/** Every token to set: a VS Code theme's, then the colours picked over them. */
export function pageTokens(a: Appearance, light: boolean): Record<string, string> {
  return { ...(a.theme ? themeTokens(themeInMode(a.theme, light)) : {}), ...tokenOverrides(a, light) };
}

const [appearance, setAppearanceSignal] = createSignal<Appearance>(DEFAULT_APPEARANCE);
const [localTheme, setThemeSignal] = createSignal<Theme>("system");
/** Whether the page is in its light mode now (a VS Code theme's mode, else the theme picked or the computer's). */
const [pageIsLight, setPageIsLight] = createSignal(false);
export { appearance, pageIsLight };

/** Light, dark or the computer's: the synced choice, else this computer's own setting. */
export const theme = (): Theme => appearance().mode ?? localTheme();

let applied: string[] = [];
let windowTheme: string | undefined;
const systemDark = () => typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches;

/** Puts the colours and the theme on the page. */
function apply() {
  const root = document.documentElement;
  const vsCodeTheme = appearance().theme;
  const light = isLight(theme(), systemDark(), vsCodeTheme);
  root.dataset.theme = light ? "light" : "dark";
  setPageIsLight(light);
  root.classList.toggle("vscode-theme", vsCodeTheme !== null);
  for (const name of applied) root.style.removeProperty(name);
  const overrides = pageTokens(appearance(), light);
  for (const [name, value] of Object.entries(overrides)) root.style.setProperty(name, value);
  applied = Object.keys(overrides);
  root.classList.toggle("show-message-times", appearance().showMessageTimes);
  // The title bar: a one-mode VS Code theme's mode while one is selected, else the theme picked (app/src/desktop.rs
  // sets that too); only told when it changes.
  const forWindow = vsCodeTheme && forcesMode(vsCodeTheme) ? vsCodeTheme.type : theme();
  if (forWindow !== windowTheme && "__TAURI_INTERNALS__" in window) {
    windowTheme = forWindow;
    getCurrentWindow()
      .setTheme(forWindow === "system" ? null : forWindow)
      .catch(() => {});
  }
}

export function setAppearance(next: Appearance) {
  // From the core, the theme is as the account has it (another device may have written it): read it as clients do.
  setAppearanceSignal({ ...next, theme: readSyncedTheme(next.theme) });
  apply();
}

export function setTheme(next: Theme) {
  setThemeSignal(next);
  apply();
}

/** Follows the computer's light or dark mode while the theme does. */
export function watchSystemTheme() {
  if (typeof matchMedia !== "function") return;
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => theme() === "system" && apply());
  apply();
}

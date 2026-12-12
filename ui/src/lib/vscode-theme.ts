// VS Code colour themes (the format T3 Code uses), like omnia-android's `OmniaVsCodeThemes.kt` (reading a theme's
// `.json` or an extension's `.vsix`) and `OmniaVsCodeColors.kt` (`OmniaThemeRoles`: the theme's colours mapped onto
// omnia's, with fallbacks and readable text). The selected theme syncs in account data `appearance`'s `theme`, in the
// form omnia-server's docs/ACCOUNT_DATA.md specifies ([`VsCodeTheme`]); the themes imported on this computer are kept
// by the core (core/src/matrix/themes.rs) with their full `tokenColors`, which the code highlighter uses.

import { unzipSync } from "fflate";
import { EMBER, GROVE, IRIS, OCEAN, T3_CHAT, T3_CODE } from "./t3-themes";

/** A theme as synced: the colour keys omnia reads ([`KEYS`]) and its `tokenColors` resolved for the code
 * highlighter ([`CODE_ROLES`]). Colours are VS Code's `#RRGGBB` or `#RRGGBBAA` (alpha last). */
export type VsCodeTheme = {
  name: string;
  type: "dark" | "light";
  colors: Record<string, string>;
  tokens?: Record<string, string>;
  /** A theme's dark half (T3 Code's own themes): the top-level colours are then the light half, `type` is light, and
   * the theme follows the app's light or dark mode instead of forcing one. */
  dark?: ThemeHalf;
};

/** One mode's colours of a theme with a light and a dark half. */
export type ThemeHalf = { colors: Record<string, string>; tokens?: Record<string, string> };

/** Whether the theme sets light or dark itself (it has one mode), rather than following the app's. */
export const forcesMode = (theme: VsCodeTheme) => !theme.dark;

/** The theme as it looks in a mode: its dark half in dark mode when it has one, else itself. */
export function themeInMode(theme: VsCodeTheme, light: boolean): VsCodeTheme {
  if (!theme.dark) return theme;
  if (light) return { name: theme.name, type: "light", colors: theme.colors, ...(theme.tokens ? { tokens: theme.tokens } : {}) };
  return { name: theme.name, type: "dark", colors: theme.dark.colors, ...(theme.dark.tokens ? { tokens: theme.dark.tokens } : {}) };
}

/** A theme imported on this computer: also its TextMate rules, for the highlighter. Only [`VsCodeTheme`]'s keys sync. */
export type LibraryTheme = VsCodeTheme & { tokenColors?: unknown[] };

/** omnia's own keys in a theme's `colors` (ACCOUNT_DATA.md): the bubbles, which a theme saved from the colours picked in
 * Settings keeps. Without them, your bubbles are the accent and other people's the widget colour. */
export const MY_BUBBLE_KEY = "omnia.myBubble";
export const OTHER_BUBBLE_KEY = "omnia.otherBubble";

/** The VS Code colour keys omnia reads (T3 Code's set; the list in ACCOUNT_DATA.md). */
export const KEYS = [
  "editor.background", "editorPane.background", "sideBar.background", "activityBar.background",
  "panel.background", "editorWidget.background", "menu.background", "quickInput.background",
  "dropdown.background", "input.background", "textCodeBlock.background", "terminal.background",
  "editor.foreground", "sideBar.foreground", "terminal.foreground", "input.placeholderForeground",
  "descriptionForeground", "textLink.foreground",
  "editorGroup.border", "sideBar.border", "panel.border", "input.border",
  "button.background", "button.foreground", "badge.background", "badge.foreground", "activityBarBadge.background",
  "activityBarBadge.foreground", "progressBar.background", "list.activeSelectionBackground",
  "list.inactiveSelectionBackground", "list.hoverBackground", "editor.selectionBackground",
  "terminal.selectionBackground", "scrollbarSlider.background", "editorCursor.foreground",
  "terminalCursor.foreground",
  "editorError.foreground", "editorWarning.foreground",
  "editor.findMatchBackground", "editor.findMatchForeground",
  "editor.findMatchHighlightBackground", "editor.findMatchHighlightForeground",
  MY_BUBBLE_KEY, OTHER_BUBBLE_KEY,
];

/** What the highlighter colours, each from the theme's `tokenColors` (TextMate scopes, best first): the phone's
 * `OmniaCodeRole`. `plain` is the rule without a scope. */
export const CODE_ROLES: { key: string; scopes: string[] }[] = [
  { key: "comment", scopes: ["comment.line", "comment.block", "comment"] },
  { key: "string", scopes: ["string.quoted", "string"] },
  { key: "number", scopes: ["constant.numeric", "constant"] },
  { key: "constant", scopes: ["constant.language", "constant"] },
  { key: "keyword", scopes: ["keyword.control", "keyword", "storage.type", "storage"] },
  { key: "type", scopes: ["entity.name.type", "support.type", "entity.name.class", "support.class", "storage.type"] },
  { key: "function", scopes: ["entity.name.function", "support.function", "meta.function-call"] },
  { key: "operator", scopes: ["keyword.operator", "punctuation"] },
];

/** The largest theme file or `.vsix` read. */
export const MAX_BYTES = 20 * 1024 * 1024;

// ---- Colours ----

/** Channels 0-255, alpha 0-1. */
export type Rgba = { r: number; g: number; b: number; a: number };

/** `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (VS Code's forms; alpha last), or `null`. */
export function parseVsCodeColor(text: unknown): Rgba | null {
  if (typeof text !== "string") return null;
  let hex = text.trim().replace(/^#/, "");
  if (!/^[0-9a-f]+$/i.test(hex)) return null;
  if (hex.length === 3 || hex.length === 4) hex = [...hex].map((c) => c + c).join("");
  if (hex.length !== 6 && hex.length !== 8) return null;
  const n = (i: number) => parseInt(hex.slice(i, i + 2), 16);
  return { r: n(0), g: n(2), b: n(4), a: hex.length === 8 ? n(6) / 255 : 1 };
}

/** `#RRGGBB`, or `#RRGGBBAA` when translucent (VS Code's order). */
export function vsHex(c: Rgba): string {
  const two = (v: number) => Math.round(v).toString(16).padStart(2, "0").toUpperCase();
  const rgb = "#" + two(c.r) + two(c.g) + two(c.b);
  const alpha = Math.round(c.a * 255);
  return alpha === 255 ? rgb : rgb + two(alpha);
}

/** A CSS colour. */
export function cssColor(c: Rgba): string {
  return c.a >= 1 ? vsHex(c).toLowerCase() : `rgba(${Math.round(c.r)}, ${Math.round(c.g)}, ${Math.round(c.b)}, ${+c.a.toFixed(3)})`;
}

/** `c` drawn over `under` (opaque if `under` is). */
export function compositeOver(c: Rgba, under: Rgba): Rgba {
  const a = c.a + under.a * (1 - c.a);
  if (a === 0) return { r: 0, g: 0, b: 0, a: 0 };
  const mix = (x: number, y: number) => (x * c.a + y * under.a * (1 - c.a)) / a;
  return { r: mix(c.r, under.r), g: mix(c.g, under.g), b: mix(c.b, under.b), a };
}

export function lerp(from: Rgba, to: Rgba, t: number): Rgba {
  const mix = (x: number, y: number) => x + (y - x) * t;
  return { r: mix(from.r, to.r), g: mix(from.g, to.g), b: mix(from.b, to.b), a: mix(from.a, to.a) };
}

const withAlpha = (c: Rgba, a: number): Rgba => ({ ...c, a });

/** Relative luminance (sRGB). */
export function luminance(c: Rgba): number {
  const channel = (v: number) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
}

/** WCAG contrast ratio, 1 to 21 (`a` drawn over `b`). */
export function contrast(a: Rgba, b: Rgba): number {
  const la = luminance(compositeOver(a, b));
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

/** `color` if it reads well enough on `background`, else whichever of it and `fallback` reads better. */
export function readable(color: Rgba | null, background: Rgba, fallback: Rgba, minimum = 3): Rgba {
  if (!color) return fallback;
  if (contrast(color, background) >= minimum) return color;
  return contrast(fallback, background) > contrast(color, background) ? fallback : color;
}

function saturation(c: Rgba): number {
  const max = Math.max(c.r, c.g, c.b);
  const min = Math.min(c.r, c.g, c.b);
  return max === 0 ? 0 : (max - min) / max;
}

const BLACK: Rgba = { r: 0, g: 0, b: 0, a: 1 };
const WHITE: Rgba = { r: 255, g: 255, b: 255, a: 1 };

/** VS Code's `type` (or an extension's `uiTheme`): dark, light, or `null` if it says neither. */
export function isDarkType(type: unknown): boolean | null {
  switch (typeof type === "string" ? type.toLowerCase() : "") {
    case "dark":
    case "hc-black":
    case "vs-dark":
    case "hc":
      return true;
    case "light":
    case "hc-light":
    case "vs":
      return false;
    default:
      return null;
  }
}

/** Like T3 Code: a background below 0.18 relative luminance is a dark theme (no background: dark). */
export function isDarkBackground(background: Rgba | null): boolean {
  return !background || luminance(compositeOver(background, BLACK)) < 0.18;
}

// ---- Reading theme files ----

/** `text` without `//` and `/* *\/` comments and without commas before `}` or `]`, leaving strings alone (JSONC). */
export function stripJsonc(text: string): string {
  let out = "";
  let i = 0;
  const skipComment = (j: number): number => {
    if (text[j] === "/" && text[j + 1] === "/") {
      while (j < text.length && text[j] !== "\n") j++;
      return j;
    }
    if (text[j] === "/" && text[j + 1] === "*") {
      const end = text.indexOf("*/", j + 2);
      return end < 0 ? text.length : end + 2;
    }
    return j;
  };
  while (i < text.length) {
    const c = text[i];
    if (c === '"') {
      // A string, escapes and all.
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
      continue;
    }
    const after = skipComment(i);
    if (after !== i) {
      i = after;
      continue;
    }
    if (c === ",") {
      // A trailing comma: the next thing that isn't space or a comment closes the object or array.
      let j = i + 1;
      for (;;) {
        if (j < text.length && /\s/.test(text[j])) j++;
        else {
          const next = skipComment(j);
          if (next === j) break;
          j = next;
        }
      }
      if (text[j] !== "}" && text[j] !== "]") out += c;
      i++;
      continue;
    }
    out += c;
    i++;
  }
  return out;
}

/** JSON with comments and trailing commas; `null` if it still isn't JSON. */
export function parseJsonc(text: string): unknown {
  try {
    return JSON.parse(stripJsonc(text.replace(/^﻿/, "")));
  } catch {
    return null;
  }
}

type Json = Record<string, unknown>;
const isObject = (v: unknown): v is Json => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (v: unknown): string | null => (typeof v === "string" ? v : null);

/** A TextMate rule of `tokenColors`: the scope selectors it applies to and its foreground. */
type TokenRule = { scopes: string[]; foreground: Rgba };

function tokenRules(tokenColors: unknown): TokenRule[] {
  if (!Array.isArray(tokenColors)) return [];
  return tokenColors.flatMap((rule): TokenRule[] => {
    if (!isObject(rule) || !isObject(rule.settings)) return [];
    const foreground = parseVsCodeColor(rule.settings.foreground);
    if (!foreground) return [];
    const scope = rule.scope;
    const scopes = scope === undefined ? [""] : Array.isArray(scope) ? scope.filter((s) => typeof s === "string") : (str(scope) ?? "").split(",");
    return [{ scopes: scopes.map((s: string) => s.trim()), foreground }];
  });
}

/**
 * The colour of each highlighter role: for each of its scopes (best first), the rule whose selector matches it most
 * specifically (`string` matches `string.quoted`; a later rule wins a tie, as in TextMate). Only single-scope selectors
 * count, as in ACCOUNT_DATA.md.
 */
export function resolveTokens(tokenColors: unknown): Record<string, string> {
  const rules = tokenRules(tokenColors);
  const out: Record<string, string> = {};
  const plain = rules.filter((r) => r.scopes.includes("")).pop();
  if (plain) out.plain = vsHex(plain.foreground);
  for (const role of CODE_ROLES) {
    for (const scope of role.scopes) {
      let best: Rgba | null = null;
      let bestLength = -1;
      for (const rule of rules) {
        for (const selector of rule.scopes) {
          if (!selector || selector.includes(" ")) continue;
          if ((scope === selector || scope.startsWith(selector + ".")) && selector.length >= bestLength) {
            best = rule.foreground;
            bestLength = selector.length;
          }
        }
      }
      if (best) {
        out[role.key] = vsHex(best);
        break;
      }
    }
  }
  return out;
}

/** Reads a file a theme refers to, by its path relative to the theme. */
type Include = (path: string) => string | null;

function withIncludes(root: Json, include: Include, depth: number): Json {
  const path = str(root.include);
  if (!path || depth > 4) return root;
  const parentText = include(path);
  const parent = parentText === null ? null : parseJsonc(parentText);
  if (!isObject(parent)) return root;
  const base = withIncludes(parent, include, depth + 1);
  // The theme's colours over its parent's; its token rules after its parent's, so they win.
  const colors = { ...(isObject(base.colors) ? base.colors : {}), ...(isObject(root.colors) ? root.colors : {}) };
  const tokenColors = [...(Array.isArray(base.tokenColors) ? base.tokenColors : []), ...(Array.isArray(root.tokenColors) ? root.tokenColors : [])];
  return { ...base, ...root, colors, tokenColors };
}

/**
 * Reads a theme file. `fallbackName` names a theme without a `name`; `uiTheme` is the extension's (used when the theme
 * has no `type`); `include` reads a file the theme refers to. `null` if it isn't a theme.
 */
export function parseTheme(text: string, options: { fallbackName?: string; uiTheme?: string | null; include?: Include } = {}): LibraryTheme | null {
  const root = parseJsonc(text);
  if (!isObject(root)) return null;
  const include = options.include ?? (() => null);
  const merged = withIncludes(root, include, 0);
  if (!isObject(merged.colors) && merged.tokenColors === undefined) return null;
  const colors: Record<string, string> = {};
  const all = isObject(merged.colors) ? merged.colors : {};
  for (const key of KEYS) {
    const c = parseVsCodeColor(all[key]);
    if (c) colors[key] = vsHex(c);
  }
  const name = [merged.displayName, merged.name].map(str).find((n) => n?.trim()) ?? options.fallbackName ?? "Theme";
  const dark =
    isDarkType(merged.type) ??
    isDarkType(options.uiTheme) ??
    isDarkBackground(parseVsCodeColor(colors["editor.background"] ?? colors["editorPane.background"]));
  // tokenColors may also be the path of a JSON file holding them (a .tmTheme can't be read).
  let tokenColors: unknown = merged.tokenColors;
  const tokenPath = str(tokenColors);
  if (tokenPath) {
    const fileText = include(tokenPath);
    const file = fileText === null ? null : parseJsonc(fileText);
    tokenColors = Array.isArray(file) ? file : isObject(file) ? (file.tokenColors ?? file.settings) : undefined;
  }
  const rules = Array.isArray(tokenColors) ? tokenColors : undefined;
  const tokens = resolveTokens(rules);
  return {
    name: name.trim(),
    type: dark ? "dark" : "light",
    colors,
    ...(Object.keys(tokens).length ? { tokens } : {}),
    ...(rules ? { tokenColors: rules } : {}),
  };
}

/** `a/./b/../c` as `a/c`. */
function normalise(path: string): string {
  const parts: string[] = [];
  for (const part of path.replace(/\\/g, "/").split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return parts.join("/");
}

/** The themes in a `.vsix` (a zip; `extension/package.json`'s `contributes.themes` lists them), by their labels. */
export function readVsix(bytes: Uint8Array): LibraryTheme[] {
  let total = 0;
  const entries = unzipSync(bytes, {
    // Only the JSON files: themes, their includes, package.json and package.nls.json (the labels).
    filter: (file) => {
      if (!file.name.toLowerCase().endsWith(".json")) return false;
      total += file.originalSize;
      return total <= MAX_BYTES;
    },
  });
  const decoder = new TextDecoder();
  const files = new Map<string, string>();
  for (const [name, data] of Object.entries(entries)) files.set(normalise(name), decoder.decode(data));
  const read = (path: string) => files.get(path) ?? null;
  const manifest = parseJsonc(read("extension/package.json") ?? "");
  if (!isObject(manifest) || !isObject(manifest.contributes) || !Array.isArray(manifest.contributes.themes)) return [];
  const nls = parseJsonc(read("extension/package.nls.json") ?? "");
  return manifest.contributes.themes.flatMap((entry): LibraryTheme[] => {
    if (!isObject(entry) || !str(entry.path)) return [];
    const file = normalise("extension/" + entry.path);
    const text = read(file);
    if (text === null) return [];
    let label = str(entry.label);
    // "%key%" labels are in package.nls.json.
    if (label && label.length > 1 && label.startsWith("%") && label.endsWith("%")) {
      const key = label.slice(1, -1);
      label = (isObject(nls) && str(nls[key])) || key;
    }
    const dir = file.slice(0, file.lastIndexOf("/"));
    const theme = parseTheme(text, {
      fallbackName: label ?? file.slice(file.lastIndexOf("/") + 1).replace(/\.json$/i, ""),
      uiTheme: str(entry.uiTheme),
      include: (relative) => read(normalise(dir + "/" + relative)),
    });
    if (!theme) return [];
    // The extension's label is what VS Code shows; the file's name is often a family name ("Dracula").
    return [label ? { ...theme, name: label } : theme];
  });
}

/** The themes in a file the user picked: a `.vsix` (a zip, whatever its name says) or a theme's JSON. Empty if
 * neither, or too large. */
export function readThemeFile(bytes: Uint8Array, fileName: string | null): LibraryTheme[] {
  if (bytes.length > MAX_BYTES) return [];
  if (bytes.length > 4 && bytes[0] === 0x50 && bytes[1] === 0x4b) {
    try {
      return readVsix(bytes);
    } catch {
      return [];
    }
  }
  const base = (fileName ?? "").split(/[\\/]/).pop()!.replace(/\.[^.]*$/, "").trim();
  const theme = parseTheme(new TextDecoder().decode(bytes), { fallbackName: base || "Theme" });
  return theme ? [theme] : [];
}

/** Only what syncs (ACCOUNT_DATA.md's `theme`): no `tokenColors`. */
export function syncedForm(theme: VsCodeTheme): VsCodeTheme {
  const half = (h: ThemeHalf): ThemeHalf => ({ colors: h.colors, ...(h.tokens ? { tokens: h.tokens } : {}) });
  return { name: theme.name, type: theme.type, ...half(theme), ...(theme.dark ? { dark: half(theme.dark) } : {}) };
}

// ---- omnia's colours from a theme ----

/** omnia's own defaults (theme/tokens.css), for keys a theme leaves out. */
const DEFAULTS = {
  dark: { canvas: "#0B0B10", text: "#EBEEF2", accent: "#9171F9", critical: "#FD3E3C", warning: "#F5A524" },
  light: { canvas: "#FFFFFF", text: "#1B1D22", accent: "#7A47F1", critical: "#D51928", warning: "#B45309" },
};

/** omnia's colours worked out from a theme (the phone's `OmniaThemeRoles`). All are opaque except the text
 * selection and the scrollbar. */
export type ThemeRoles = {
  canvas: Rgba;
  sidebar: Rgba;
  widget: Rgba;
  input: Rgba;
  codeBackground: Rgba;
  text: Rgba;
  textSecondary: Rgba;
  placeholder: Rgba;
  link: Rgba;
  border: Rgba;
  inputBorder: Rgba;
  accent: Rgba;
  button: Rgba;
  onButton: Rgba;
  badge: Rgba;
  onBadge: Rgba;
  selection: Rgba;
  hover: Rgba;
  textSelection: Rgba;
  cursor: Rgba;
  scrollbar: Rgba;
  error: Rgba;
  warning: Rgba;
  findMatch: Rgba;
  findMatchText: Rgba;
  findHighlight: Rgba;
  findHighlightText: Rgba;
  myBubble: Rgba;
  otherBubble: Rgba;
  codeText: Record<string, Rgba>;
};

/** Black or white, whichever reads on `background`. */
const contentOn = (background: Rgba): Rgba => (luminance(background) > 0.5 ? BLACK : WHITE);

/**
 * omnia's colours from a theme. A key the theme leaves out is taken from a related one, then from omnia's default for
 * the theme's mode; text that would be hard to read on its background falls back to the default.
 */
export function themeRoles(theme: VsCodeTheme): ThemeRoles {
  const base = theme.type === "light" ? DEFAULTS.light : DEFAULTS.dark;
  const def = (hex: string) => parseVsCodeColor(hex)!;
  const color = (...keys: string[]) => {
    for (const key of keys) {
      const c = parseVsCodeColor(theme.colors[key]);
      if (c) return c;
    }
    return null;
  };
  const opaque = (under: Rgba, ...keys: string[]) => {
    const c = color(...keys);
    return c ? compositeOver(c, under) : null;
  };

  const canvas = opaque(def(base.canvas), "editor.background", "editorPane.background") ?? def(base.canvas);
  const text = readable(opaque(canvas, "editor.foreground", "sideBar.foreground", "terminal.foreground"), canvas, def(base.text));
  const sidebar = opaque(canvas, "sideBar.background", "activityBar.background") ?? canvas;
  const widget =
    opaque(canvas, "editorWidget.background", "menu.background", "quickInput.background", "dropdown.background") ?? lerp(canvas, text, 0.06);
  const input = opaque(canvas, "input.background") ?? widget;
  const codeBackground = opaque(canvas, "textCodeBlock.background", "terminal.background") ?? input;
  const textSecondary = readable(opaque(canvas, "descriptionForeground"), canvas, lerp(text, canvas, 0.3));
  const placeholder = readable(opaque(input, "input.placeholderForeground"), input, lerp(text, input, 0.45), 2);
  const border = opaque(canvas, "editorGroup.border", "sideBar.border", "panel.border") ?? lerp(canvas, text, 0.14);
  const inputBorder = opaque(canvas, "input.border", "editorGroup.border") ?? border;
  const accent = accentOf(theme, canvas) ?? def(base.accent);
  const button = opaque(canvas, "button.background") ?? accent;
  const onButton = readable(opaque(button, "button.foreground"), button, contentOn(button));
  const badge = opaque(canvas, "activityBarBadge.background", "badge.background") ?? accent;
  const onBadge = readable(opaque(badge, "activityBarBadge.foreground", "badge.foreground"), badge, contentOn(badge));
  const selection = opaque(canvas, "list.activeSelectionBackground", "list.inactiveSelectionBackground") ?? compositeOver(withAlpha(accent, 0.25), canvas);
  const hover = opaque(canvas, "list.hoverBackground") ?? lerp(canvas, text, 0.06);
  const selectionColor = color("editor.selectionBackground", "terminal.selectionBackground");
  const textSelection = selectionColor ? withAlpha(selectionColor, Math.min(selectionColor.a, 0.6)) : withAlpha(accent, 0.35);
  const cursorColor = color("editorCursor.foreground", "terminalCursor.foreground");
  const cursor = cursorColor ? withAlpha(cursorColor, 1) : accent;
  const scrollbar = color("scrollbarSlider.background") ?? withAlpha(text, 0.3);
  const error = readable(opaque(canvas, "editorError.foreground"), canvas, def(base.critical));
  const warning = readable(opaque(canvas, "editorWarning.foreground"), canvas, def(base.warning));
  const findMatch = opaque(canvas, "editor.findMatchBackground") ?? compositeOver(withAlpha(accent, 0.4), canvas);
  const findHighlight = opaque(canvas, "editor.findMatchHighlightBackground") ?? compositeOver(withAlpha(accent, 0.2), canvas);
  const otherBubble = opaque(canvas, OTHER_BUBBLE_KEY) ?? (contrast(widget, canvas) >= 1.15 ? widget : lerp(canvas, text, 0.12));
  const codeText: Record<string, Rgba> = {};
  for (const key of ["plain", ...CODE_ROLES.map((r) => r.key)]) {
    const token = parseVsCodeColor(theme.tokens?.[key]);
    codeText[key] = readable(token ? compositeOver(token, codeBackground) : null, codeBackground, text, 2);
  }
  return {
    canvas,
    sidebar,
    widget,
    input,
    codeBackground,
    text,
    textSecondary,
    placeholder,
    link: readable(opaque(canvas, "textLink.foreground"), canvas, readable(accent, canvas, text)),
    border,
    inputBorder,
    accent,
    button,
    onButton,
    badge,
    onBadge,
    selection,
    hover,
    textSelection,
    cursor,
    scrollbar,
    error,
    warning,
    findMatch,
    findMatchText: readable(opaque(findMatch, "editor.findMatchForeground"), findMatch, text),
    findHighlight,
    findHighlightText: readable(opaque(findHighlight, "editor.findMatchHighlightForeground"), findHighlight, text),
    myBubble: opaque(canvas, MY_BUBBLE_KEY) ?? accent,
    otherBubble,
    codeText,
  };
}

/** The accent: the first colourful one of the button, progress bar, badges and link (themes like Dracula give buttons
 * a grey, which would make badges grey), else the button's. */
function accentOf(theme: VsCodeTheme, canvas: Rgba): Rgba | null {
  const candidates = ["button.background", "progressBar.background", "activityBarBadge.background", "badge.background", "textLink.foreground"]
    .map((key) => parseVsCodeColor(theme.colors[key]))
    .filter((c): c is Rgba => c !== null)
    .map((c) => compositeOver(c, canvas));
  return candidates.find((c) => saturation(c) >= 0.3 && contrast(c, canvas) >= 1.5) ?? candidates[0] ?? null;
}

/**
 * The page's colour tokens (theme/tokens.css, and theme/vscode.css's own) for a theme. The colours picked in Settings
 * go over these (lib/appearance.ts).
 */
export function themeTokens(theme: VsCodeTheme): Record<string, string> {
  const r = themeRoles(theme);
  const away = theme.type === "light" ? BLACK : WHITE;
  const css = cssColor;
  return {
    "--canvas": css(r.canvas),
    "--sidebar": css(r.sidebar),
    "--surface": css(r.input),
    "--surface-strong": css(r.widget),
    "--hover": css(r.hover),
    "--selected": css(r.selection),
    "--text": css(r.text),
    "--text-secondary": css(r.textSecondary),
    "--placeholder": css(r.placeholder),
    "--divider": css(r.border),
    "--border": css(r.border),
    "--input-border": css(r.inputBorder),
    "--link": css(r.link),
    "--accent": css(r.accent),
    "--accent-hover": css(lerp(r.accent, away, 0.1)),
    "--accent-pressed": css(lerp(r.accent, away, 0.2)),
    "--on-accent": css(contentOn(r.accent)),
    "--button": css(r.button),
    "--button-hover": css(lerp(r.button, r.onButton, 0.1)),
    "--button-pressed": css(lerp(r.button, r.onButton, 0.2)),
    "--on-button": css(r.onButton),
    "--badge": css(r.badge),
    "--on-badge": css(r.onBadge),
    "--critical": css(r.error),
    "--warning": css(r.warning),
    "--bubble-own": css(r.myBubble),
    "--on-bubble-own": css(contentOn(r.myBubble)),
    "--bubble-other": css(r.otherBubble),
    // A bubble colour picked in Settings and saved in the theme gets black or white text, as when picked.
    "--on-bubble-other": css(theme.colors[OTHER_BUBBLE_KEY] ? contentOn(r.otherBubble) : readable(r.text, r.otherBubble, contentOn(r.otherBubble), 4.5)),
    "--code-bg": css(r.codeBackground),
    "--code-text": css(r.codeText.plain),
    "--text-selection": css(r.textSelection),
    "--caret": css(r.cursor),
    "--scrollbar": css(r.scrollbar),
    "--find-match": css(r.findMatch),
    "--find-match-text": css(r.findMatchText),
    "--find-highlight": css(r.findHighlight),
    "--find-highlight-text": css(r.findHighlightText),
  };
}

// ---- The code highlighter's theme ----

/** The TextMate scopes each resolved token colour stands for, for a theme that has only those (one that arrived by
 * sync). */
const ROLE_SCOPES: Record<string, string[]> = {
  comment: ["comment", "punctuation.definition.comment"],
  string: ["string", "punctuation.definition.string"],
  number: ["constant.numeric"],
  constant: ["constant.language", "constant.character", "constant.other", "variable.language"],
  keyword: ["keyword", "storage"],
  type: ["entity.name.type", "support.type", "entity.name.class", "support.class"],
  function: ["entity.name.function", "support.function", "meta.function-call"],
  operator: ["keyword.operator", "punctuation"],
};

/** A Shiki (VS Code) theme: the full `tokenColors` of a theme imported here, else rules made from the resolved
 * `tokens`. The background and plain text are omnia's (the code block's). */
export function shikiTheme(theme: LibraryTheme, id: string) {
  const roles = themeRoles(theme);
  let tokenColors: unknown[];
  if (theme.tokenColors?.length) {
    // Without the theme's own scope-less rule: the plain text is the readable one worked out above.
    tokenColors = theme.tokenColors.filter((rule) => isObject(rule) && rule.scope !== undefined);
  } else {
    // Operators first, so `keyword` (keyword.operator matches it too) is overridden by the more specific rule.
    const order = ["operator", "keyword", "comment", "string", "number", "constant", "type", "function"];
    tokenColors = order.flatMap((key) => (theme.tokens?.[key] ? [{ scope: ROLE_SCOPES[key], settings: { foreground: theme.tokens[key] } }] : []));
  }
  return {
    name: id,
    type: theme.type,
    colors: { "editor.background": vsHex(roles.codeBackground), "editor.foreground": vsHex(roles.codeText.plain) },
    settings: [{ settings: { foreground: vsHex(roles.codeText.plain), background: vsHex(roles.codeBackground) } }, ...tokenColors],
  };
}

// ---- Themes that come with omnia ----

/**
 * T3 Code's "Dracula PyCharm" (id `dracula-pycharm`), as omnia-android has it (`OmniaBuiltInThemes`): Dracula's colours
 * on PyCharm's darker chrome, a purple side bar and selections, pink for the cursor and orange for the find match.
 */
export const DRACULA_PYCHARM: VsCodeTheme = {
  name: "Dracula PyCharm",
  type: "dark",
  colors: {
    "editor.background": "#21222C",
    "panel.background": "#191A21",
    "activityBar.background": "#191A21",
    "input.background": "#282A36",
    "editorWidget.background": "#343746",
    "menu.background": "#343746",
    "textCodeBlock.background": "#282A36",
    "terminal.background": "#282A36",
    "sideBar.background": "#2B2340",
    "editor.foreground": "#F8F8F2",
    "sideBar.foreground": "#F8F8F2",
    "terminal.foreground": "#F8F8F2",
    "descriptionForeground": "#97A3CB",
    "input.placeholderForeground": "#6272A4",
    "textLink.foreground": "#BD93F9",
    "editorGroup.border": "#44475A",
    "panel.border": "#44475A",
    "sideBar.border": "#4B3D73",
    "input.border": "#6272A4",
    "button.background": "#BD93F9",
    "button.foreground": "#191A21",
    "badge.background": "#BD93F9",
    "badge.foreground": "#191A21",
    "activityBarBadge.background": "#BD93F9",
    "activityBarBadge.foreground": "#191A21",
    "progressBar.background": "#BD93F9",
    "list.activeSelectionBackground": "#7555A8",
    "list.inactiveSelectionBackground": "#4B3D73",
    "list.hoverBackground": "#3A2F5A",
    "editor.selectionBackground": "#44475A",
    "terminal.selectionBackground": "#44475A",
    "scrollbarSlider.background": "#44475A",
    "editorCursor.foreground": "#FF79C6",
    "terminalCursor.foreground": "#FF79C6",
    "editorError.foreground": "#FF5555",
    "editorWarning.foreground": "#F1FA8C",
    "editor.findMatchBackground": "#FFB86C",
    "editor.findMatchForeground": "#191A21",
    "editor.findMatchHighlightBackground": "#8C6C1F",
    "editor.findMatchHighlightForeground": "#F8F8F2",
  },
  tokens: {
    plain: "#F8F8F2",
    comment: "#97A3CB",
    string: "#F1FA8C",
    number: "#BD93F9",
    constant: "#BD93F9",
    keyword: "#FF79C6",
    type: "#8BE9FD",
    function: "#8BE9FD",
    operator: "#FF79C6",
  },
};

/** Offered before the imported themes, in the phone's order; they can't be removed. */
export const BUILT_IN_THEMES: VsCodeTheme[] = [T3_CODE, T3_CHAT, GROVE, OCEAN, EMBER, IRIS, DRACULA_PYCHARM];

/** The phone's wallpaper theme (Android 12+): it syncs the phone's colours, which are offered as they are here. */
export const MATERIAL_YOU = "Material You";

/** The names of the themes that come with the apps, never in the synced list of imported ones (ACCOUNT_DATA.md
 * `themes`). */
export const BUILT_IN_NAMES = new Set([...BUILT_IN_THEMES.map((t) => t.name), MATERIAL_YOU]);

export const isBuiltIn = (theme: VsCodeTheme) => BUILT_IN_THEMES.some((t) => t.name === theme.name);

/** The synced form of a theme from the account (or this computer's copy); `null` if it isn't one. */
export function readSyncedTheme(value: unknown): VsCodeTheme | null {
  if (!isObject(value)) return null;
  const name = str(value.name)?.trim();
  if (!name) return null;
  const map = (v: unknown) => {
    const out: Record<string, string> = {};
    if (isObject(v)) for (const [k, c] of Object.entries(v)) if (parseVsCodeColor(c)) out[k] = c as string;
    return out;
  };
  const half = (v: unknown): ThemeHalf => {
    const tokens = map(isObject(v) ? v.tokens : null);
    return { colors: map(isObject(v) ? v.colors : null), ...(Object.keys(tokens).length ? { tokens } : {}) };
  };
  const light = half(value);
  // With a dark half, the top level is the light half.
  if (isObject(value.dark)) return { name, type: "light", ...light, dark: half(value.dark) };
  const colors = light.colors;
  const dark = isDarkType(value.type) ?? isDarkBackground(parseVsCodeColor(colors["editor.background"] ?? colors["editorPane.background"]));
  return { name, type: dark ? "dark" : "light", ...light };
}

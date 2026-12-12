// Chat themes, like Google Messages' (omnia-android's `OmniaChatThemes`, `OmniaChatPalette` and `OmniaChatTheme`): a
// colour per chat, or a photo whose colour it is, stored in account data `chat_themes`. The bubbles, background and
// accent are made from the colour with Material You's `SchemeContent` (Google's `@material/material-color-utilities`,
// Apache-2.0), so they're the same numbers as on the phone.

import { Hct, QuantizerCelebi, SchemeContent, Score } from "@material/material-color-utilities";
import { createMemo, createSignal } from "solid-js";
import { pageIsLight } from "./appearance";
import { core } from "./core";
import { session } from "./session";

/** One chat's theme, as the core parsed `chat_themes` (`#RRGGBB`, and the photo's `mxc://` URL). */
export type ChatTheme = { color: string; wallpaper?: string | null; /** How much the photo is darkened, 0 to 0.6. */ dim?: number | null };

/** The most a photo can be dimmed (core `chat_themes.rs` `MAX_DIM`). */
export const MAX_DIM = 0.6;

/** A photo's dim as a number from 0 to 0.6 (anything else, or not a number, is 0), in steps of 0.01. */
export function clampDim(v: number | null | undefined): number {
  if (typeof v !== "number" || !Number.isFinite(v) || v <= 0) return 0;
  return Math.round(Math.min(v, MAX_DIM) * 100) / 100;
}

/** `#RRGGBB` or `RRGGBB` (any case, spaces around) as uppercase `#RRGGBB`; `null` if it isn't six hex digits. */
export function normalizeHexColor(input: string): string | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(input.trim());
  return m ? `#${m[1].toUpperCase()}` : null;
}

/** Google Messages' theme colours, the picker's presets: blue, teal, green, yellow, orange, red, pink, purple, grey. */
export const PRESETS: { name: string; color: string }[] = [
  { name: "Blue", color: "#1A73E8" },
  { name: "Teal", color: "#00897B" },
  { name: "Green", color: "#1E8E3E" },
  { name: "Yellow", color: "#F9AB00" },
  { name: "Orange", color: "#E8710A" },
  { name: "Red", color: "#D93025" },
  { name: "Pink", color: "#E52592" },
  { name: "Purple", color: "#9334E6" },
  { name: "Grey", color: "#5F6368" },
];

/** A theme's colours in one mode, as CSS colours. */
export type ChatPalette = {
  /** Your own bubbles: strong, with white text. */
  myBubble: string;
  /** Others' bubbles: a pale (light) or deep (dark) tint. */
  otherBubble: string;
  /** The chat's background when there's no photo. */
  background: string;
  /** Buttons, links, the send button. */
  accent: string;
};

/** `#RRGGBB` as an opaque ARGB number; `null` if it isn't one. */
export function parseSeed(color: string): number | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(color.trim());
  return m ? (0xff000000 | parseInt(m[1], 16)) >>> 0 : null;
}

/** An ARGB number as `#RRGGBB`. */
export function hexOf(argb: number): string {
  return "#" + (argb & 0xffffff).toString(16).padStart(6, "0").toUpperCase();
}

/** The colours made from `seed` (`#RRGGBB`) in light or dark mode: your bubbles are tone 40 of the primary, others' are
 * tone 90 (light) or 25 (dark) of the secondary, the background tone 96 or 6 of the neutral, the accent tone 40 or 50. */
export function paletteFor(seed: string, dark: boolean): ChatPalette | null {
  const argb = parseSeed(seed);
  if (argb === null) return null;
  const scheme = new SchemeContent(Hct.fromInt(argb), dark, 0);
  return {
    myBubble: hexOf(scheme.primaryPalette.tone(40)),
    otherBubble: hexOf(scheme.secondaryPalette.tone(dark ? 25 : 90)),
    background: hexOf(scheme.neutralPalette.tone(dark ? 6 : 96)),
    accent: hexOf(scheme.primaryPalette.tone(dark ? 50 : 40)),
  };
}

const MAX_COLORS = 128;

/** The colour a theme for a photo is made from: Material You's choice for a wallpaper (the image's colours quantised
 * and scored for how much they stand out), or `fallback` for a photo without any (black and white). `pixels` are ARGB,
 * best from a small copy of the photo (a few thousand are plenty). */
export function seedOfPixels(pixels: number[], fallback: string = PRESETS[0].color): string {
  if (pixels.length === 0) return fallback;
  const quantized = QuantizerCelebi.quantize(pixels, MAX_COLORS);
  const best = Score.score(quantized, { desired: 1, fallbackColorARGB: parseSeed(fallback) ?? 0xff1a73e8, filter: true })[0];
  return best === undefined ? fallback : hexOf(best);
}

const WALLPAPER_SIDE = 1600;

/** Draws the picture at most `side` pixels on its longest side. */
function drawn(bitmap: ImageBitmap, side: number): { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D } {
  const scale = Math.min(1, side / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("Couldn't read the picture");
  context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return { canvas, context };
}

/** The opaque pixels of a canvas as ARGB numbers. */
function pixelsOfCanvas({ canvas, context }: { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D }): number[] {
  const data = context.getImageData(0, 0, canvas.width, canvas.height).data;
  const pixels: number[] = [];
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3] < 255) continue;
    pixels.push(((0xff << 24) | (data[i] << 16) | (data[i + 1] << 8) | data[i + 2]) >>> 0);
  }
  return pixels;
}

/** The picture as a JPEG of at most 1600 pixels (the phone's size), and the colour its theme is made from. */
export async function wallpaperOf(bytes: Uint8Array): Promise<{ jpeg: Uint8Array; color: string }> {
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart]));
  try {
    const color = seedOfPixels(pixelsOfCanvas(drawn(bitmap, 64)));
    const { canvas } = drawn(bitmap, WALLPAPER_SIDE);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.85));
    if (!blob) throw new Error("Couldn't prepare the picture");
    return { jpeg: new Uint8Array(await blob.arrayBuffer()), color };
  } finally {
    bitmap.close();
  }
}

/** Black or white text, whichever reads on `background` (`#RRGGBB`). */
function readableOn(background: string): string {
  const v = parseInt(background.slice(1), 16);
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.04045 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  const luminance = 0.2126 * channel((v >> 16) & 255) + 0.7152 * channel((v >> 8) & 255) + 0.0722 * channel(v & 255);
  return luminance > 0.5 ? "#000000" : "#ffffff";
}

/** The page's colour tokens a palette sets inside the chat (`theme/tokens.css`). Your bubbles and the accent have white
 * text; the chat's text colour follows its background. */
export function paletteTokens(p: ChatPalette, dark: boolean, withPhoto: boolean, dim?: number | null): Record<string, string> {
  const text = dark ? "#ebeef2" : "#1b1d22";
  return {
    "--accent": p.accent,
    "--accent-hover": p.accent,
    "--accent-pressed": p.accent,
    "--on-accent": "#ffffff",
    "--badge": p.accent,
    "--bubble-own": p.myBubble,
    "--on-bubble-own": "#ffffff",
    "--bubble-other": p.otherBubble,
    "--on-bubble-other": readableOn(p.otherBubble),
    "--canvas": p.background,
    ...(withPhoto ? { "--chat-photo": "1", "--chat-photo-dim": String(clampDim(dim)) } : {}),
    "--text": text,
  };
}

/** The themes by room (a merged chat's is keyed by its main room). */
export function chatThemes(): Record<string, ChatTheme> {
  return (session.settings.chat_themes as { rooms?: Record<string, ChatTheme> } | undefined)?.rooms ?? {};
}

/** The theme of the open chat, if it has one. */
export const openChatTheme = createMemo(() => {
  const room = session.openRoomId();
  return room ? (chatThemes()[room] ?? null) : null;
});

/** The tokens to set on the open chat, in the page's current mode, or none. */
export const openChatTokens = createMemo<Record<string, string>>(() => {
  const theme = openChatTheme();
  if (!theme) return {};
  const dark = !pageIsLight();
  const palette = paletteFor(theme.color, dark);
  return palette ? paletteTokens(palette, dark, !!theme.wallpaper, theme.dim) : {};
});

/** Gives the chat a colour (no photo), or takes its theme away with `null`. */
export const setChatColor = (room: string, color: string | null) => core.changeSettings({ type: "setChatTheme", room, color, wallpaper: null });

/** Darkens the chat's photo by `dim` (0 to 0.6), keeping its colour and photo. Does nothing for a chat without a photo. */
export async function setChatPhotoDim(room: string, dim: number): Promise<void> {
  const theme = chatThemes()[room];
  if (!theme?.wallpaper) return;
  const value = clampDim(dim);
  await core.changeSettings({ type: "setChatTheme", room, color: theme.color, wallpaper: theme.wallpaper, dim: value > 0 ? value : null });
}

/** Uploads the picture to omnia's server and makes it the chat's background, with the colour Material You picks from it. */
export async function setChatPhoto(room: string, bytes: Uint8Array): Promise<void> {
  const { jpeg, color } = await wallpaperOf(bytes);
  const wallpaper = await core.uploadPicture(jpeg);
  await core.changeSettings({ type: "setChatTheme", room, color, wallpaper });
}

const [themeDialogRoom, setThemeDialogRoom] = createSignal<string | null>(null);
/** The chat whose theme picker is open. */
export { themeDialogRoom };
export const openChatThemePicker = (room: string) => setThemeDialogRoom(room);
export const closeChatThemePicker = () => setThemeDialogRoom(null);

// The VS Code colour themes offered in Settings → Colours and chat style → Theme: the ones that come with omnia, the
// synced selection (`appearance().theme`) if it isn't one of the others, and the imported ones. Imported themes sync
// to every device in account data `themes` (omnia-server's docs/ACCOUNT_DATA.md); the core also keeps the full theme
// files imported on this computer (core/src/matrix/themes.rs), whose `tokenColors` the code highlighter uses.

import { createMemo, createSignal } from "solid-js";
import { core } from "./core";
import { appearance, contentOn, pageIsLight, type Appearance } from "./appearance";
import { session } from "./session";
import {
  BUILT_IN_NAMES,
  BUILT_IN_THEMES,
  isBuiltIn,
  MY_BUBBLE_KEY,
  OTHER_BUBBLE_KEY,
  readSyncedTheme,
  readThemeFile,
  syncedForm,
  themeInMode,
  type LibraryTheme,
  type ThemeHalf,
  type VsCodeTheme,
} from "./vscode-theme";

/** The most imported themes the synced list holds. */
export const MAX_THEMES = 100;

const [local, setLocal] = createSignal<LibraryTheme[]>([]);

/** Reads the theme files imported on this computer again. */
export async function loadThemeLibrary() {
  try {
    setLocal(await core.themes());
  } catch (e) {
    console.warn("Couldn't read the imported themes", e);
  }
}

/** The synced list as clients read it: malformed entries and built-in names skipped, the first of a name wins, by
 * name. */
export function readThemeList(value: unknown): VsCodeTheme[] {
  const entries = (value as { themes?: unknown } | null | undefined)?.themes;
  const out: VsCodeTheme[] = [];
  for (const entry of Array.isArray(entries) ? entries : []) {
    const theme = readSyncedTheme(entry);
    if (theme && !BUILT_IN_NAMES.has(theme.name) && !out.some((t) => t.name === theme.name)) out.push(theme);
  }
  return out.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

/** The imported themes, from every device. */
export const library = createMemo(() => readThemeList(session.settings.themes));

/** The themes to offer after omnia's own colours: the built-in ones, the selected one if it's none of the others, then
 * the imported ones. */
export function offeredThemes(selected: VsCodeTheme | null, imported: VsCodeTheme[]): { theme: VsCodeTheme; removable: boolean }[] {
  const own = imported.filter((t) => !isBuiltIn(t));
  const synced = selected && !isBuiltIn(selected) && !own.some((t) => t.name === selected.name) ? [selected] : [];
  return [
    ...BUILT_IN_THEMES.map((theme) => ({ theme, removable: false })),
    ...synced.map((theme) => ({ theme, removable: false })),
    ...own.map((theme) => ({ theme, removable: true })),
  ];
}

/** The selected theme for the code highlighter, in the page's mode: with its full rules when its file was imported on
 * this computer (and it's still in the list). */
export const codeTheme = createMemo((): LibraryTheme | null => {
  const selected = appearance().theme;
  if (!selected) return null;
  const shown = themeInMode(selected, pageIsLight());
  const file = library().some((t) => t.name === selected.name) && !selected.dark ? local().find((t) => t.name === selected.name && t.type === selected.type) : undefined;
  return file?.tokenColors ? { ...shown, tokenColors: file.tokenColors } : shown;
});

/** Whether adding `themes` would take the synced list past [`MAX_THEMES`]. */
export function overLimit(imported: VsCodeTheme[], themes: VsCodeTheme[]): boolean {
  const names = new Set(imported.map((t) => t.name));
  for (const t of themes) if (!BUILT_IN_NAMES.has(t.name)) names.add(t.name);
  return names.size > MAX_THEMES;
}

/** Imports the themes in raw `.json` or `.vsix` bytes (all of them), on every device; empty if it has none. */
export async function importThemeBytes(bytes: Uint8Array, fileName: string | null): Promise<LibraryTheme[]> {
  const themes = readThemeFile(bytes, fileName);
  if (themes.length) {
    if (overLimit(library(), themes)) throw new Error(`omnia keeps at most ${MAX_THEMES} imported themes. Remove some first.`);
    await core.addThemes(themes);
    await loadThemeLibrary();
    await core.changeSettings({ type: "addThemes", themes: themes.filter((t) => !BUILT_IN_NAMES.has(t.name)).map(syncedForm) });
  }
  return themes;
}

/** Imports the themes in a file (all of them), on every device; empty if it has none. */
export async function importThemeFile(file: File): Promise<LibraryTheme[]> {
  return importThemeBytes(new Uint8Array(await file.arrayBuffer()), file.name);
}

/** Removes an imported theme on every device. */
export async function removeTheme(name: string) {
  await core.changeSettings({ type: "removeTheme", name });
  await core.removeTheme(name);
  await loadThemeLibrary();
}

/** A colour picked in Settings (`#AARRGGBB`) as VS Code writes it (`#RRGGBB`, or `#RRGGBBAA` when not opaque). */
function vsColor(argb: string, opaque = false): string {
  const hex = argb.replace(/^#/, "").toUpperCase();
  const alpha = opaque ? "FF" : hex.slice(0, 2);
  return "#" + hex.slice(2) + (alpha === "FF" ? "" : alpha);
}

/** Whether there's anything to save as a theme: a theme selected or a colour picked. */
export const hasThemeToSave = (a: Appearance) =>
  !!(a.theme || a.accent || a.myBubble || a.otherBubble || a.darkBackground || a.lightBackground);

/**
 * The selected theme (or omnia's own colours, as a theme with a light and a dark half) with the colours picked in
 * Settings put in, named `name`, so it looks the same with no colours picked: the accent as the button, progress bar
 * and badges (which clients take the accent from), each mode's background as `editor.background`, and the bubbles as
 * omnia's own keys.
 */
export function savedTheme(a: Appearance, name: string): VsCodeTheme {
  const base: VsCodeTheme = a.theme ?? { name, type: "light", colors: {}, dark: { colors: {} } };
  const half = (h: ThemeHalf, light: boolean): ThemeHalf => {
    const colors = { ...h.colors };
    if (a.accent) {
      const on = contentOn(a.accent).toUpperCase();
      for (const key of ["button.background", "progressBar.background", "badge.background", "activityBarBadge.background"]) colors[key] = vsColor(a.accent);
      for (const key of ["button.foreground", "badge.foreground", "activityBarBadge.foreground"]) colors[key] = on;
    }
    if (a.myBubble) colors[MY_BUBBLE_KEY] = vsColor(a.myBubble);
    if (a.otherBubble) colors[OTHER_BUBBLE_KEY] = vsColor(a.otherBubble);
    const background = light ? a.lightBackground : a.darkBackground;
    if (background) colors["editor.background"] = vsColor(background, true);
    return { colors, ...(h.tokens ? { tokens: h.tokens } : {}) };
  };
  const top = half(base, base.type === "light");
  return { name, type: base.type, ...top, ...(base.dark ? { dark: half(base.dark, false) } : {}) };
}

/** Why `name` can't be a saved theme's name, or `null` if it can. */
export function savedThemeNameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "Give it a name.";
  if (BUILT_IN_NAMES.has(trimmed) || trimmed.toLowerCase() === "omnia") return "That's the name of a theme that comes with omnia.";
  return null;
}

/** Saves the colours in use as a theme on every device (replacing an imported one of the same name) and returns it.
 * A theme imported on this computer keeps its full code colours under the new name. */
export async function saveAsTheme(a: Appearance, name: string): Promise<VsCodeTheme> {
  const problem = savedThemeNameProblem(name);
  if (problem) throw new Error(problem);
  const theme = savedTheme(a, name.trim());
  if (overLimit(library(), [theme])) throw new Error(`omnia keeps at most ${MAX_THEMES} imported themes. Remove some first.`);
  await core.changeSettings({ type: "addThemes", themes: [syncedForm(theme)] });
  const file = a.theme && !a.theme.dark ? local().find((t) => t.name === a.theme!.name && t.type === a.theme!.type) : undefined;
  if (file?.tokenColors && !theme.dark) {
    await core.addThemes([{ ...theme, tokenColors: file.tokenColors }]);
    await loadThemeLibrary();
  }
  return theme;
}

import { describe, expect, it } from "vitest";
import { zipSync, strToU8 } from "fflate";
import {
  BUILT_IN_THEMES,
  DRACULA_PYCHARM,
  forcesMode,
  themeInMode,
  compositeOver,
  contrast,
  parseTheme,
  parseVsCodeColor,
  readSyncedTheme,
  readThemeFile,
  shikiTheme,
  stripJsonc,
  syncedForm,
  themeRoles,
  themeTokens,
  vsHex,
  type Rgba,
} from "./vscode-theme";

/** Dracula's real theme file (2.25.1, from Open VSX; MIT, see testdata/DRACULA-LICENSE.txt): it has no `type`. */
import draculaJson from "./testdata/dracula.json?raw";
const hex = (c: Rgba) => vsHex(c);
const color = (text: string) => parseVsCodeColor(text)!;

describe("VS Code themes", () => {
  it("gives Dracula's main surfaces and text their colours", () => {
    const theme = parseTheme(draculaJson)!;
    expect(theme.name).toBe("Dracula");
    // No "type": dark from the background's luminance.
    expect(theme.type).toBe("dark");
    const r = themeRoles(theme);
    expect(hex(r.canvas)).toBe("#282A36");
    expect(hex(r.text)).toBe("#F8F8F2");
    expect(hex(r.sidebar)).toBe("#21222C");
    expect(hex(r.border)).toBe("#BD93F9");
    expect(hex(r.inputBorder)).toBe("#191A21");
    expect(hex(r.button)).toBe("#44475A");
    // Dracula's button is grey, so the accent is its first colourful one: the progress bar's pink.
    expect(hex(r.accent)).toBe("#FF79C6");
    expect(hex(r.error)).toBe("#FF5555");
    expect(hex(r.placeholder)).toBe("#6272A4");
    // Translucent keys are drawn over the background.
    expect(hex(r.hover)).toBe(hex(compositeOver(color("#44475A75"), color("#282A36"))));

    const tokens = themeTokens(theme);
    expect(tokens["--canvas"]).toBe("#282a36");
    expect(tokens["--sidebar"]).toBe("#21222c");
    expect(tokens["--accent"]).toBe("#ff79c6");
    expect(tokens["--critical"]).toBe("#ff5555");
  });

  it("resolves Dracula's token colours for the highlighter", () => {
    expect(parseTheme(draculaJson)!.tokens).toMatchObject({
      comment: "#6272A4",
      string: "#F1FA8C",
      number: "#BD93F9",
      constant: "#BD93F9",
      keyword: "#FF79C6",
      type: "#8BE9FD",
      function: "#50FA7B",
    });
  });

  it("reads JSONC with comments and trailing commas", () => {
    const theme = parseTheme(`// pydracula
      {
        "name": "pydracula", /* a comment */
        "type": "dark",
        "colors": {
          "editor.background": "#1e1f29", // trailing comma next
          "editor.foreground": "#fff",
          "textLink.foreground": "#8be9fdcc",
          "not.read": "#123456",
        },
        "tokenColors": [{"scope": ["comment", "punctuation.definition.comment"], "settings": {"foreground": "#6272a4"}},],
      }`)!;
    expect(theme.name).toBe("pydracula");
    expect(theme.colors).toEqual({ "editor.background": "#1E1F29", "editor.foreground": "#FFFFFF", "textLink.foreground": "#8BE9FDCC" });
    expect(theme.tokens?.comment).toBe("#6272A4");
  });

  it("leaves strings that look like comments alone", () => {
    expect(stripJsonc(`{"a": "http://x/*y*/", "b": [1, 2,], "c": "say \\"hi\\" // ok"}`)).toBe(
      `{"a": "http://x/*y*/", "b": [1, 2], "c": "say \\"hi\\" // ok"}`,
    );
  });

  it("keeps a partial theme readable", () => {
    // Only a light background: everything else falls back, and the text is dark.
    const theme = parseTheme(`{"name": "Bare", "colors": {"editor.background": "#fafafa"}}`)!;
    expect(theme.type).toBe("light");
    const r = themeRoles(theme);
    expect(hex(r.canvas)).toBe("#FAFAFA");
    expect(contrast(r.text, r.canvas)).toBeGreaterThanOrEqual(4.5);
    expect(contrast(r.textSecondary, r.canvas)).toBeGreaterThanOrEqual(3);

    // Unreadable text (dark grey on black) is replaced by the default.
    const bad = parseTheme(`{"name": "Bad", "type": "dark", "colors": {"editor.background": "#000000", "editor.foreground": "#111111"}}`)!;
    expect(contrast(themeRoles(bad).text, color("#000000"))).toBeGreaterThanOrEqual(4.5);
  });

  it("lists a .vsix's themes from its package.json, following includes", () => {
    const vsix = zipSync({
      "extension/package.json": strToU8(`{"contributes": {"themes": [
        {"label": "%theme.label%", "uiTheme": "vs-dark", "path": "./theme/dracula.json"},
        {"label": "Child", "uiTheme": "vs", "path": "./theme/child.json"}
      ]}}`),
      "extension/package.nls.json": strToU8(`{"theme.label": "Dracula Theme"}`),
      "extension/theme/dracula.json": strToU8(draculaJson),
      // Includes its parent: the parent's colours, with its own on top.
      "extension/theme/child.json": strToU8(`{"include": "./dracula.json", "colors": {"editor.background": "#ffffff"}}`),
      "extension/icon.png": strToU8("not json"),
    });
    const themes = readThemeFile(vsix, "dracula.vsix");
    expect(themes.map((t) => t.name)).toEqual(["Dracula Theme", "Child"]);
    expect(themes[0].type).toBe("dark");
    expect(themes[1].colors["editor.background"]).toBe("#FFFFFF");
    expect(themes[1].colors["editor.foreground"]).toBe("#F8F8F2");
    // Dracula's file says nothing of its type; the child's (missing) type comes from uiTheme "vs".
    expect(themes[1].type).toBe("light");
    expect(themes[1].tokens?.keyword).toBe("#FF79C6");
  });

  it("gives nothing for a file that isn't a theme", () => {
    expect(readThemeFile(strToU8("not json"), "x.json")).toEqual([]);
    expect(readThemeFile(strToU8(`{"some": "json"}`), "x.json")).toEqual([]);
    expect(readThemeFile(zipSync({ "a.txt": strToU8("x") }), "x.vsix")).toEqual([]);
  });

  it("names a theme without a name after its file", () => {
    expect(readThemeFile(strToU8(`{"colors": {"editor.background": "#000"}}`), "C:\\themes\\midnight.json")[0].name).toBe("midnight");
  });

  it("syncs only what ACCOUNT_DATA.md lists, and reads it back", () => {
    const theme = parseTheme(draculaJson)!;
    expect(theme.tokenColors?.length).toBeGreaterThan(10);
    const synced = syncedForm(theme);
    expect(Object.keys(synced).sort()).toEqual(["colors", "name", "tokens", "type"]);
    expect(readSyncedTheme(JSON.parse(JSON.stringify(synced)))).toEqual(synced);
    expect(readSyncedTheme({ name: " " })).toBeNull();
    expect(readSyncedTheme("x")).toBeNull();
  });

  it("parses colours in VS Code's forms", () => {
    expect(parseVsCodeColor("#abc")).toEqual({ r: 0xaa, g: 0xbb, b: 0xcc, a: 1 });
    expect(vsHex(color("#abc8"))).toBe("#AABBCC88");
    expect(vsHex(color("#44475A75"))).toBe("#44475A75");
    expect(parseVsCodeColor("red")).toBeNull();
  });

  it("has Dracula PyCharm with its design sheet's colours", () => {
    const r = themeRoles(DRACULA_PYCHARM);
    expect(hex(r.canvas)).toBe("#21222C");
    expect(hex(r.text)).toBe("#F8F8F2");
    expect(hex(r.textSecondary)).toBe("#97A3CB");
    expect(hex(r.button)).toBe("#BD93F9");
    expect(hex(r.onButton)).toBe("#191A21");
    expect(hex(r.accent)).toBe("#BD93F9");
    expect(hex(r.otherBubble)).toBe("#343746");
  });

  it("makes a highlighter theme from the full rules, or from the synced tokens", () => {
    const full = shikiTheme(parseTheme(draculaJson)!, "a");
    expect(full.settings.length).toBeGreaterThan(20);
    expect(full.colors["editor.background"]).toBe("#282A36");
    const synced = shikiTheme(syncedForm(parseTheme(draculaJson)!), "b");
    expect(synced.settings).toContainEqual({ scope: ["string", "punctuation.definition.string"], settings: { foreground: "#F1FA8C" } });
  });
});

describe("themes with a light and a dark half", () => {
  const grove = BUILT_IN_THEMES.find((t) => t.name === "Grove")!;

  it("show the half for the mode and sync both", () => {
    expect(forcesMode(grove)).toBe(false);
    expect(forcesMode(DRACULA_PYCHARM)).toBe(true);
    const dark = themeInMode(grove, false);
    expect(dark.type).toBe("dark");
    expect(dark.colors).toBe(grove.dark!.colors);
    expect(themeInMode(grove, true).colors).toBe(grove.colors);
    expect(themeInMode(DRACULA_PYCHARM, true)).toBe(DRACULA_PYCHARM);
    const synced = syncedForm(grove);
    expect(readSyncedTheme(JSON.parse(JSON.stringify(synced)))).toEqual(synced);
    // A dark half makes the top level the light half, whatever its type says.
    expect(readSyncedTheme({ name: "X", type: "dark", colors: {}, dark: { colors: {} } })?.type).toBe("light");
  });

  it("every built-in colour is a colour", () => {
    for (const t of BUILT_IN_THEMES) for (const c of [...Object.values(t.colors), ...Object.values(t.dark?.colors ?? {})]) expect(parseVsCodeColor(c)).not.toBeNull();
  });
});

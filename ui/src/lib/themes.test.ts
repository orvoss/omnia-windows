import { describe, expect, it } from "vitest";
import { MAX_THEMES, hasThemeToSave, offeredThemes, overLimit, readThemeList, savedTheme, savedThemeNameProblem } from "./themes";
import { BUILT_IN_THEMES, DRACULA_PYCHARM, readSyncedTheme, themeInMode, type VsCodeTheme } from "./vscode-theme";
import { DEFAULT_APPEARANCE, pageTokens, type Appearance } from "./appearance";

const theme = (name: string): VsCodeTheme => ({ name, type: "dark", colors: {} });
const builtIn = BUILT_IN_THEMES.map((t) => t.name);

describe("offered themes", () => {
  it("lists the built-in ones, a synced one not in the list, then the imported ones", () => {
    const offered = offeredThemes(theme("From the phone"), [theme("Mine")]);
    expect(offered.map((o) => [o.theme.name, o.removable])).toEqual([
      ...builtIn.map((name) => [name, false]),
      ["From the phone", false],
      ["Mine", true],
    ]);
    // Selected and imported: listed once.
    expect(offeredThemes(theme("Mine"), [theme("Mine")]).map((o) => o.theme.name)).toEqual([...builtIn, "Mine"]);
    expect(offeredThemes(DRACULA_PYCHARM, []).length).toBe(builtIn.length);
    expect(builtIn).toEqual(["T3 Code", "T3 Chat", "Grove", "Ocean", "Ember", "Iris", "Dracula PyCharm"]);
  });
});

describe("the synced list", () => {
  it("skips bad entries, built-in names and later duplicates, sorted by name", () => {
    const list = readThemeList({
      themes: [
        { name: "zeta", type: "dark", colors: { "editor.background": "#000001" } },
        "nonsense",
        { name: " " },
        { name: "Material You", colors: {} },
        { name: "Ocean", colors: {} },
        { name: "Alpha", type: "light", colors: {}, dark: { colors: { "editor.background": "#000000" } } },
        { name: "zeta", type: "dark", colors: { "editor.background": "#000002" } },
      ],
    });
    expect(list.map((t) => t.name)).toEqual(["Alpha", "zeta"]);
    expect(list[0].dark?.colors["editor.background"]).toBe("#000000");
    expect(list[1].colors["editor.background"]).toBe("#000001");
    expect(readThemeList(undefined)).toEqual([]);
    expect(readThemeList({ themes: 3 })).toEqual([]);
  });

  it("holds at most a hundred", () => {
    const full = Array.from({ length: MAX_THEMES }, (_, i) => theme(`T${i}`));
    expect(overLimit(full, [theme("T1"), theme("Grove")])).toBe(false);
    expect(overLimit(full, [theme("New")])).toBe(true);
  });
});

describe("saving the colours in use as a theme", () => {
  const picked: Appearance = {
    ...DEFAULT_APPEARANCE,
    accent: "#FF22C55E",
    myBubble: "#FF0EA5E9",
    otherBubble: "#FF3A3A3C",
    darkBackground: "#FF101826",
    lightBackground: "#FFF5F3FF",
  };
  const BUBBLES_AND_CANVAS = ["--canvas", "--accent", "--badge", "--bubble-own", "--on-bubble-own", "--bubble-other", "--on-bubble-other"];
  // The same colour however it's written (`#rrggbb` or `rgb(…)`).
  const hex = (css: string) => {
    const m = /^rgb\((\d+), (\d+), (\d+)\)$/.exec(css);
    return m ? "#" + m.slice(1).map((v) => (+v).toString(16).padStart(2, "0")).join("") : css.toLowerCase();
  };
  const pick = (tokens: Record<string, string>) => Object.fromEntries(BUBBLES_AND_CANVAS.map((k) => [k, hex(tokens[k])]));

  for (const base of [DRACULA_PYCHARM, BUILT_IN_THEMES[0], null]) {
    it(`looks like the theme with the colours picked: ${base?.name ?? "omnia's own"}`, () => {
      const before = { ...picked, theme: base };
      const saved = readSyncedTheme(JSON.parse(JSON.stringify(savedTheme(before, "Mine"))))!;
      expect(saved.name).toBe("Mine");
      const after = { ...DEFAULT_APPEARANCE, theme: saved };
      for (const light of base && !base.dark ? [base.type === "light"] : [true, false]) {
        expect(pick(pageTokens(after, light))).toEqual(pick(pageTokens({ ...before, theme: base ?? saved }, light)));
        expect(themeInMode(saved, light).colors["editor.background"]).toBe(light ? "#F5F3FF" : "#101826");
      }
      expect(saved.colors["omnia.otherBubble"]).toBe("#3A3A3C");
      expect(saved.colors["button.foreground"]).toBe("#FFFFFF");
      if (base) expect(saved.tokens).toEqual(base.tokens);
    });
  }

  it("needs something to save and a name that isn't a built-in theme's", () => {
    expect(hasThemeToSave(DEFAULT_APPEARANCE)).toBe(false);
    expect(hasThemeToSave({ ...DEFAULT_APPEARANCE, accent: "#FF22C55E" })).toBe(true);
    expect(savedThemeNameProblem(" ")).not.toBeNull();
    expect(savedThemeNameProblem("Ocean")).not.toBeNull();
    expect(savedThemeNameProblem("Material You")).not.toBeNull();
    expect(savedThemeNameProblem(" Ocean at night ")).toBeNull();
  });
});

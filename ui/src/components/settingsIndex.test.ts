import { describe, expect, it } from "vitest";
import { badgeSettingLabel, closeToTrayLabel } from "../lib/platform";
import { SETTINGS_GROUPS } from "../lib/settingsRows";
import { SETTINGS_INDEX, anchorId, searchSettings } from "./settingsIndex";

const pages = import.meta.glob<string>("./{Settings,AppearanceSettings,NotificationSettings,AccountSettings,AdBlockingSettings,ProfileHero}.tsx", {
  query: "?raw",
  import: "default",
  eager: true,
});
const titleOf = (section: string) => SETTINGS_GROUPS.flat().find((r) => r.kind === section)!.title;
const labels = (q: string) => searchSettings(q, titleOf).map((e) => e.label);

describe("settings search", () => {
  it("finds nothing for an empty query", () => {
    expect(labels("")).toEqual([]);
    expect(labels("   ")).toEqual([]);
  });

  it("matches labels, case-insensitively", () => {
    expect(labels("CLIPBOARD")).toContain("Clipboard Sync");
    expect(labels("gemini")).toContain("Gemini Key");
  });

  it("ranks a label that starts with the word above one that only contains it", () => {
    const found = labels("notif");
    expect(found[0]).toBe("Notifications");
    expect(found.indexOf("Show Notifications")).toBeGreaterThan(0);
  });

  it("matches keywords and the words of a row's summary", () => {
    expect(labels("tray")).toContain(closeToTrayLabel());
    expect(labels("sponsored")).toContain("Hide Posts Marked as Ads");
    expect(labels("taskbar")).toContain(badgeSettingLabel());
  });

  it("finds This Computer's rows by their macOS words", () => {
    for (const q of ["dock", "menu bar", "mac", "macos"]) {
      const found = labels(q);
      expect(found).toContain("This Computer");
      expect(found).toContain(badgeSettingLabel());
      expect(found).toContain(closeToTrayLabel());
      expect(found).toContain("Start omnia with the Computer");
    }
  });

  it("needs every word to match", () => {
    expect(labels("clipboard sync")).toContain("Clipboard Sync");
    expect(labels("clipboard zzzz")).toEqual([]);
  });

  it("finds the colour slots and each result carries its section and anchor", () => {
    const [accent] = searchSettings("accent", titleOf);
    expect(accent.section).toBe("appearance");
    expect(accent.anchor).toBe("appearance-accent");
  });

  it("matches the section's name too", () => {
    expect(searchSettings("account", titleOf).some((e) => e.section === "account" && e.anchor === "account-blocked")).toBe(true);
  });

  it("finds updates and report, on the About page", () => {
    expect(searchSettings("update", titleOf)[0].anchor).toBe("about-updates");
    expect(searchSettings("problem", titleOf)[0].anchor).toBe("about-report");
  });
});

describe("the index", () => {
  it("has a section's row for every row of Settings", () => {
    for (const row of SETTINGS_GROUPS.flat()) {
      expect(SETTINGS_INDEX.some((e) => e.section === row.kind && !e.anchor), row.kind).toBe(true);
    }
  });

  it("has only sections that exist", () => {
    const kinds = new Set(SETTINGS_GROUPS.flat().map((r) => r.kind));
    for (const e of SETTINGS_INDEX) expect(kinds.has(e.section), e.label).toBe(true);
  });

  it("points every anchor at an id in the pages' source", () => {
    const source = Object.values(pages).join("\n");
    // Ids the source writes out, as `setting-x`, `id="x"` for Toggle or `anchorId("x")`, and the colour slots' template.
    const known = new Set<string>();
    for (const m of source.matchAll(/id="setting-([\w-]+)"/g)) known.add(m[1]);
    for (const m of source.matchAll(/anchorId\("([\w-]+)"\)/g)) known.add(m[1]);
    for (const m of source.matchAll(/<Toggle[^>]*?\bid="([\w-]+)"/gs)) known.add(m[1]);
    expect(source).toContain("`setting-appearance-${slot.slot}`");
    for (const e of SETTINGS_INDEX) {
      if (!e.anchor) continue;
      if (e.anchor.startsWith("appearance-") && ["accent", "myBubble", "otherBubble", "darkBackground", "lightBackground"].includes(e.anchor.slice(11))) continue;
      expect(known.has(e.anchor), `${e.label}: ${anchorId(e.anchor)}`).toBe(true);
    }
  });
});

/** Title Case as omnia writes it: these stay lowercase unless first or last; "omnia" always does. */
const MINOR = new Set(["a", "an", "the", "and", "but", "or", "nor", "for", "in", "on", "of", "at", "by", "to", "as", "over", "with", "from", "when"]);
function isTitleCase(text: string): boolean {
  const words = text.split(/\s+/);
  return words.every((word, i) => {
    const bare = word.replace(/^[^\p{L}]+/u, "");
    if (bare === "") return true;
    if (/^omnia(['’]s)?$/.test(bare)) return true;
    const lower = MINOR.has(bare.replace(/[^\p{L}]+$/u, "")) && i !== 0 && i !== words.length - 1;
    return lower ? bare === bare.toLowerCase() : /^\p{Lu}/u.test(bare);
  });
}

describe("the index's capitalisation", () => {
  it("writes every label that names a row or section in Title Case", () => {
    // Buttons keep sentence case.
    const buttons = new Set(["Save as a new theme", "Reset colours", "Source code"]);
    const bad = SETTINGS_INDEX.map((e) => e.label).filter((l) => !buttons.has(l) && !isTitleCase(l));
    expect(bad).toEqual([]);
  });

  it("titles every Settings row in Title Case", () => {
    expect(SETTINGS_GROUPS.flat().map((r) => r.title).filter((t) => !isTitleCase(t))).toEqual([]);
  });

  it("recognises what isn't Title Case", () => {
    expect(isTitleCase("Show the Message in Notifications")).toBe(true);
    expect(isTitleCase("Show the message in notifications")).toBe(false);
    expect(isTitleCase("Calls on my other devices")).toBe(false);
  });
});

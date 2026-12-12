// Settings in Telegram's style (omnia-android's `OmniaSettingsStyle`): rows grouped into rounded cards, each row's icon
// white on a coloured rounded square, and a short one-line summary under its title.

import type { IconName } from "../components/Icon";
import { staysInTraySummary } from "./platform";

/** Telegram's tile colours (`OmniaSettingsStyle`). */
export const TILE = {
  red: "#EF5350",
  orange: "#F5A33B",
  amber: "#E8B730",
  deepOrange: "#F07B3F",
  green: "#4CBF56",
  teal: "#34B7C1",
  blue: "#3E9BF2",
  indigo: "#5B7CE6",
  purple: "#9A6DE8",
  pink: "#E5689B",
  grey: "#8A94A6",
} as const;

/** What a row opens, or does. */
export type RowKind = "notifications" | "appearance" | "translation" | "ads" | "reactions" | "computer" | "account" | "about";

export type SettingsRow = { kind: RowKind; title: string; icon: IconName; color: string };

/** The main page's cards, top to bottom. No two rows share a colour, so no two nearby ones do. */
export const SETTINGS_GROUPS: SettingsRow[][] = [
  [
    { kind: "notifications", title: "Notifications", icon: "bell", color: TILE.red },
    { kind: "appearance", title: "Appearance", icon: "palette", color: TILE.purple },
    { kind: "translation", title: "Translation", icon: "translate", color: TILE.blue },
    { kind: "ads", title: "Ad Blocking", icon: "hidden", color: TILE.pink },
    { kind: "reactions", title: "Reactions and Writing", icon: "smile", color: TILE.amber },
  ],
  [
    { kind: "computer", title: "This Computer", icon: "monitor", color: TILE.teal },
    { kind: "account", title: "Account", icon: "user", color: TILE.indigo },
  ],
  [
    { kind: "about", title: "About omnia", icon: "info", color: TILE.grey },
  ],
];

/** "1 network" / "3 networks". */
const networks = (n: number) => `${n} network${n === 1 ? "" : "s"}`;

/** Notifications' summary: off, or on with how many networks are set quieter than every message. */
export function notificationsSummary(on: boolean, quieterNetworks: number): string {
  if (!on) return "Off";
  return quieterNetworks > 0 ? `On · ${networks(quieterNetworks)} set quieter` : "On · every message";
}

/** Appearance's summary: the colour theme if one is in use (it forces its own light or dark), else the light, dark or
 * follow-the-computer choice. */
export function appearanceSummary(themeLabel: string, colourTheme: { name: string; type: string; dark?: unknown } | null): string {
  if (!colourTheme) return themeLabel;
  // A theme with a light and a dark half follows the mode picked.
  return `${colourTheme.name} · ${colourTheme.dark ? themeLabel.toLowerCase() : colourTheme.type}`;
}

/** Translation's summary: the language and the Gemini key. */
export function translationSummary(hasGeminiKey: boolean): string {
  return hasGeminiKey ? "Telegram, then Gemini" : "Telegram translates first";
}

/** This computer's summary: what runs with it. */
export function computerSummary(s: { startWithComputer: boolean; closeToTray: boolean }): string {
  const parts = [s.startWithComputer ? "Starts with the computer" : null, s.closeToTray ? staysInTraySummary() : null].filter(Boolean) as string[];
  if (parts.length === 0) return "Starts and quits as you do";
  const text = parts.join(", ");
  return text[0].toUpperCase() + text.slice(1);
}

/** Reactions and writing's summary. */
export function reactionsSummary(favourites: number, formatButton: boolean): string {
  return `${favourites} favourite${favourites === 1 ? "" : "s"} · formatting button ${formatButton ? "on" : "off"}`;
}

// How each network looks: its name, colour and logo. Mirrors `Network::info` in core/src/omnia/network.rs, which
// mirrors omnia-android's OmniaNetwork.kt. Keep the three in step.

import type { Network } from "./core";
import logos from "./network-logos.json";

export type NetworkLook = {
  name: string;
  /** The app icon's colour as CSS. */
  color: string;
  /** Instagram's and Messenger's gradients, bottom left to top right; the others are one colour. */
  gradient?: string[];
  /** Which of `LOGOS`. */
  icon: keyof typeof LOGOS;
};

/** The core sends colours as `#AARRGGBB` (Android's); CSS wants `#RRGGBB`. */
export function cssColor(argb: string): string {
  return argb.length === 9 ? `#${argb.slice(3)}` : argb;
}

const INSTAGRAM = ["#FEDA75", "#FA7E1E", "#D62976", "#962FBF", "#4F5BD5"];
const MESSENGER = ["#0099FF", "#A033FF", "#FF5280", "#FF7061"];

export const NETWORKS: Record<Network, NetworkLook> = {
  whatsapp: { name: "WhatsApp", color: "#25D366", icon: "whatsapp" },
  signal: { name: "Signal", color: "#3A76F0", icon: "signal" },
  telegram: { name: "Telegram", color: "#26A5E4", icon: "telegram" },
  gmessages: { name: "Google Messages", color: "#1A73E8", icon: "googlemessages" },
  instagram: { name: "Instagram", color: "#E4405F", gradient: INSTAGRAM, icon: "instagram" },
  meta: { name: "Messenger", color: "#0866FF", gradient: MESSENGER, icon: "messenger" },
  discord: { name: "Discord", color: "#5865F2", icon: "discord" },
  linkedin: { name: "LinkedIn", color: "#0A66C2", icon: "linkedin" },
};

/** The CSS background of a network's badge. */
export function badgeBackground(look: NetworkLook): string {
  return look.gradient ? `linear-gradient(to top right, ${look.gradient.join(", ")})` : look.color;
}

/**
 * The logos, from omnia-android's `ic_omnia_network_*.xml`, which took them from Simple Icons (CC0,
 * https://simpleicons.org); the vector drawables' groups (scale about the centre, nudge) became `transform`s.
 * Drawn white on a 24 x 24 box. Kept in `network-logos.json` so omnia-os draws the same badge on toast pictures.
 */
export const LOGOS: Record<keyof typeof logos, { d: string; transform?: string; evenOdd?: boolean }> = logos;

// The search index of Settings: one entry per setting (and per section), each with the section it's in, its label as
// the page shows it, extra words people might type, and the anchor: the page's element has `id="setting-<anchor>"`
// (`settingsIndex.test.ts` checks every anchor is in the pages' source). Add a line here when a page gets a setting.

import type { SectionId } from "../lib/settingsNav";
import { SLOTS } from "../lib/appearance";
import { badgeSettingLabel, closeToTrayLabel, isMac } from "../lib/platform";

export type SettingEntry = {
  section: SectionId;
  label: string;
  keywords?: string;
  /** The element's id is `setting-` plus this. Without one the entry is the section itself. */
  anchor?: string;
};

export const SETTINGS_INDEX: SettingEntry[] = [
  // The sections and rows, with the words of their summaries.
  { section: "notifications", label: "Notifications", keywords: "alerts sounds networks muted chats" },
  { section: "appearance", label: "Appearance", keywords: "theme colours colors light dark chat style" },
  { section: "translation", label: "Translation", keywords: "translate language gemini telegram" },
  { section: "ads", label: "Ad Blocking", keywords: "ads adverts sponsored posts hidden reported" },
  { section: "reactions", label: "Reactions and Writing", keywords: "emoji favourites formatting button" },
  { section: "computer", label: "This Computer", keywords: "windows mac macos start tray taskbar dock menu bar clipboard calls" },
  { section: "account", label: "Account", keywords: "sessions blocked people sign out log out profile" },
  { section: "about", label: "About omnia", keywords: "version free software licence license agpl source updates report problem" },

  { section: "notifications", label: "Show Notifications", keywords: "alerts popups desktop", anchor: "notifications-show" },
  { section: "notifications", label: "Show the Message in Notifications", keywords: "preview privacy text who wrote", anchor: "notifications-previews" },
  { section: "notifications", label: "Networks", keywords: "what notifies each network telegram whatsapp signal", anchor: "notifications-networks" },
  { section: "notifications", label: "Sound for Each Network", keywords: "ringtone tone try test", anchor: "notifications-networks" },
  { section: "notifications", label: "One-to-One Chats", keywords: "direct default notify", anchor: "notifications-direct" },
  { section: "notifications", label: "Group Chats", keywords: "groups default notify", anchor: "notifications-groups" },
  { section: "notifications", label: "Muted Chats", keywords: "unmute", anchor: "notifications-muted" },

  { section: "appearance", label: "Light, Dark or Like the Computer", keywords: "mode theme night day system", anchor: "appearance-mode" },
  { section: "appearance", label: "Colour Theme", keywords: "color vs code import vsix json open vsx t3 code", anchor: "appearance-theme" },
  { section: "appearance", label: "Theme Marketplace", keywords: "browse find more themes open vsx download install vsix", anchor: "appearance-marketplace" },
  { section: "appearance", label: "Save as a new theme", keywords: "colour color export", anchor: "appearance-save-theme" },
  ...SLOTS.map((s) => ({
    section: "appearance" as const,
    label: s.title,
    keywords: `colour color ${s.detail ?? ""}`,
    anchor: `appearance-${s.slot}`,
  })),
  { section: "appearance", label: "Reset colours", keywords: "color default", anchor: "appearance-reset" },
  { section: "appearance", label: "Show Message Times", keywords: "time stamps timestamps hover", anchor: "appearance-times" },
  { section: "appearance", label: "Google's Reaction Animations", keywords: "animated emoji noto", anchor: "appearance-animations" },
  { section: "appearance", label: "Compact Chat List", keywords: "density rows small dense height", anchor: "appearance-compact" },

  { section: "translation", label: "Translate Into", keywords: "language target", anchor: "translation-language" },
  { section: "translation", label: "Gemini Key", keywords: "api google ai", anchor: "translation-gemini" },

  { section: "ads", label: "Hide Posts Marked as Ads", keywords: "sponsored advert erid", anchor: "ads-hide" },
  { section: "ads", label: "Recently Hidden", keywords: "ads", anchor: "ads-recent" },
  { section: "ads", label: "Ads You Reported", keywords: "report", anchor: "ads-reported" },

  { section: "reactions", label: "Favourite Reactions", keywords: "emoji reaction menu", anchor: "reactions-favourites" },
  { section: "reactions", label: "Show the Text Formatting Button", keywords: "aa bold italics links composer writing", anchor: "reactions-format" },
  { section: "reactions", label: "Link Previews", keywords: "preview card links urls website messages", anchor: "reactions-link-previews" },

  { section: "computer", label: "Start omnia with the Computer", keywords: "windows mac macos login startup sign in log in dock menu bar", anchor: "computer-start" },
  { section: "computer", label: badgeSettingLabel(), keywords: "badge launcher taskbar mac macos dock menu bar", anchor: "computer-taskbar" },
  ...(isMac()
    ? [{ section: "computer", label: "Show Unread Count in the Menu Bar", keywords: "badge number mac macos status bar tray", anchor: "computer-menu-bar-count" } as SettingEntry]
    : []),
  { section: "computer", label: "Clipboard Sync", keywords: "copy paste devices images files folders wayland", anchor: "computer-clipboard" },
  { section: "computer", label: "Clipboard Sync Status", keywords: "clipboard health active error sent received", anchor: "computer-clipboard-status" },
  { section: "computer", label: "Send Clipboard", keywords: "clipboard direction upload share", anchor: "computer-clipboard-send" },
  { section: "computer", label: "Receive Clipboard", keywords: "clipboard direction download accept", anchor: "computer-clipboard-receive" },
  { section: "computer", label: "Auto-Copy Received Items", keywords: "clipboard paste automatically", anchor: "computer-clipboard-auto-copy" },
  { section: "computer", label: "Sync Images", keywords: "clipboard photos screenshots", anchor: "computer-clipboard-images" },
  { section: "computer", label: "Sync Files and Folders", keywords: "clipboard attachments zip multiple", anchor: "computer-clipboard-files" },
  { section: "computer", label: "Maximum Item Size", keywords: "clipboard limit mb megabytes", anchor: "computer-clipboard-size" },
  { section: "computer", label: "Download Folder", keywords: "clipboard save directory path", anchor: "computer-clipboard-folder" },
  { section: "computer", label: "Recent Clipboard", keywords: "clipboard history buffer items save copy", anchor: "computer-clipboard-recent" },
  { section: "computer", label: "Calls on My Other Devices", keywords: "phone ringing relay", anchor: "computer-calls" },
  { section: "computer", label: closeToTrayLabel(), keywords: "close minimise minimize quit background tray mac macos dock menu bar", anchor: "computer-tray" },

  { section: "account", label: "Your Photo", keywords: "profile picture avatar camera", anchor: "account-photo" },
  { section: "account", label: "Sign Out", keywords: "log out logout user id", anchor: "account-signout" },
  { section: "account", label: "Sessions", keywords: "devices logged in sign out other", anchor: "account-sessions" },
  { section: "account", label: "Blocked People", keywords: "unblock ignore", anchor: "account-blocked" },

  { section: "about", label: "omnia's Version", keywords: "about free software", anchor: "about-version" },
  { section: "about", label: "Updates", keywords: "update check newest build version install", anchor: "about-updates" },
  { section: "about", label: "Report a Problem", keywords: "bug logs feedback", anchor: "about-report" },
  { section: "about", label: "Source code", keywords: "agpl licence license free software github", anchor: "about-source" },
];

/** How well a query's words fit an entry: 0 for no match; a label that starts with the word ranks first. */
function score(words: string[], entry: SettingEntry, sectionTitle: string): number {
  const label = entry.label.toLowerCase();
  const keywords = (entry.keywords ?? "").toLowerCase();
  const section = sectionTitle.toLowerCase();
  let total = 0;
  for (const w of words) {
    if (label.startsWith(w)) total += 4;
    else if (label.split(/[^\p{L}\p{N}]+/u).some((x) => x.startsWith(w))) total += 3;
    else if (label.includes(w)) total += 2;
    else if (keywords.includes(w)) total += 1;
    else if (section.includes(w)) total += 0.5;
    else return 0;
  }
  return total;
}

/** The entries matching a query (every word has to match the label, the keywords or the section's name), best first and
 * in the index's order among equals; none for an empty query. */
export function searchSettings(query: string, titleOf: (section: SettingEntry["section"]) => string, entries = SETTINGS_INDEX): SettingEntry[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return entries
    .map((entry, order) => ({ entry, order, s: score(words, entry, titleOf(entry.section)) }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s || a.order - b.order)
    .map((x) => x.entry);
}

/** The DOM id of a setting's element. */
export const anchorId = (anchor: string) => `setting-${anchor}`;

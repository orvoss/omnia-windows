// Telegram links in messages. A t.me or tg:// link opens the bridged chat (or the post in it) when the server's
// `/resolve` knows it, else Telegram's app (a `tg://` link through the system), else the browser. A link naming a
// message the server can't find (a discussion group's comment, history the bridge didn't bring over) would only open
// its chat, so Telegram's app comes first for those, and the chat only if the app can't be opened.

import { openUrl } from "@tauri-apps/plugin-opener";
import { core } from "./core";
import { openMatrixLink } from "./links";
import { attempt, showToast } from "./overlays";

/** How long a clicked Telegram link waits for the server to say which chat it is. */
const RESOLVE_TIMEOUT_MS = 6000;

const TELEGRAM_HOSTS = ["t.me", "telegram.me", "telegram.dog"];

const afterScheme = (lower: string) => (lower.includes("://") ? lower.slice(lower.indexOf("://") + 3) : lower);

/** Whether `href` is a Telegram link to a chat or post (t.me, telegram.me, telegram.dog, or a `tg://` link to one). */
export function isTelegramChatLink(href: string): boolean {
  const lower = href.trim().toLowerCase();
  if (lower.startsWith("tg://")) return ["tg://resolve", "tg://privatepost", "tg://join"].some((p) => lower.startsWith(p));
  const rest = afterScheme(lower);
  const host = rest.split(/[/?#]/)[0].replace(/^www\./, "");
  const path = rest.includes("/") ? rest.slice(rest.indexOf("/") + 1).split(/[?#]/)[0] : "";
  return TELEGRAM_HOSTS.includes(host) && path.trim() !== "";
}

function telegramParts(href: string): { parts: string[]; query: URLSearchParams } {
  // Names and invites keep their case; only the words that mean something are compared lowercase.
  const rest = afterScheme(href.trim());
  const query = new URLSearchParams(rest.includes("?") ? rest.slice(rest.indexOf("?") + 1).split("#")[0] : "");
  const path = rest.split(/[?#]/)[0].split("/").slice(1).filter((p) => p !== "");
  return { parts: path[0]?.toLowerCase() === "s" ? path.slice(1) : path, query };
}

const isNumber = (part: string | undefined): part is string => !!part && /^\d+$/.test(part);

/** Whether a Telegram link points at one message (a post or a comment), not just its chat: `t.me/<name>/<id>`,
 * `t.me/c/<chat>/<id>` (with a topic or thread in between), `?comment=` and `tg://` links with `post`. */
export function telegramLinkNamesMessage(href: string): boolean {
  const { parts, query } = telegramParts(href);
  if (query.has("comment")) return true;
  if (href.trim().toLowerCase().startsWith("tg://")) return query.has("post");
  const first = parts[0];
  if (!first) return false;
  if (first.startsWith("+") || first.toLowerCase() === "joinchat") return false;
  const numbers = parts.slice(1).filter(isNumber).length;
  return first.toLowerCase() === "c" ? numbers > 1 : numbers > 0;
}

/** The `tg://` link that opens a Telegram link in Telegram's app, or null when there's no such form. */
export function telegramAppLink(href: string): string | null {
  const trimmed = href.trim();
  if (trimmed.toLowerCase().startsWith("tg://")) return trimmed;
  const { parts, query } = telegramParts(trimmed);
  const first = parts[0];
  if (!first) return null;
  if (first.startsWith("+")) return `tg://join?invite=${first.slice(1)}`;
  if (first.toLowerCase() === "joinchat") return parts[1] ? `tg://join?invite=${parts[1]}` : null;
  const withExtras = (base: string, post: string | undefined, thread: string | undefined) => {
    const out = new URLSearchParams();
    if (isNumber(post)) out.set("post", post);
    const comment = query.get("comment");
    if (comment) out.set("comment", comment);
    const topic = thread ?? query.get("thread") ?? undefined;
    if (topic) out.set("thread", topic);
    return out.size ? `${base}&${out}` : base;
  };
  if (first.toLowerCase() === "c") {
    if (!isNumber(parts[1])) return null;
    const threaded = isNumber(parts[3]);
    return withExtras(`tg://privatepost?channel=${parts[1]}`, threaded ? parts[3] : parts[2], threaded ? parts[2] : undefined);
  }
  const threaded = isNumber(parts[2]);
  return withExtras(`tg://resolve?domain=${first}`, threaded ? parts[2] : parts[1], threaded ? parts[1] : undefined);
}

export type TelegramResolved = { room: string | null; eventId: string | null };

/** What a Telegram link does, in order: omnia's chat (a matrix.to permalink), Telegram's app, then omnia's chat after
 * all (a message omnia doesn't have, and no app to show it), or else the browser. */
export type TelegramPlan = { steps: ("omnia" | "app" | "browser")[]; permalink: string | null; appLink: string | null };

/** The plan for `href` given what `/resolve` said (null: the server couldn't tell). */
export function planTelegramLink(href: string, resolved: TelegramResolved | null): TelegramPlan {
  const room = resolved?.room ?? null;
  const permalink = room ? `https://matrix.to/#/${room}${resolved?.eventId ? `/${resolved.eventId}` : ""}` : null;
  // A message omnia doesn't have would only open its chat (or nothing, when that's the chat on screen).
  const missingMessage = !resolved?.eventId && telegramLinkNamesMessage(href);
  const appLink = telegramAppLink(href);
  const steps: TelegramPlan["steps"] = [];
  if (permalink && !missingMessage) steps.push("omnia");
  if (appLink) steps.push("app");
  if (permalink && missingMessage) steps.push("omnia");
  if (!permalink) steps.push("browser");
  return { steps, permalink, appLink };
}

/** Opens a clicked Telegram link as `planTelegramLink` says. */
export async function openTelegramChatLink(href: string): Promise<void> {
  let resolved: TelegramResolved | null = null;
  try {
    resolved = await Promise.race([
      core.resolveTelegramLink(href),
      new Promise<null>((resolve) => setTimeout(() => resolve(null), RESOLVE_TIMEOUT_MS)),
    ]);
  } catch {
    // The server isn't set up or out of reach: the link opens in Telegram.
  }
  const plan = planTelegramLink(href, resolved);
  for (const step of plan.steps) {
    if (step === "omnia" && plan.permalink) return openMatrixLink(plan.permalink);
    if (step === "app" && plan.appLink) {
      try {
        await openUrl(plan.appLink);
        return;
      } catch {
        // Nothing handles tg:// here: the next step.
      }
    }
    if (step === "browser") {
      const trimmed = href.trim();
      if (trimmed.toLowerCase().startsWith("tg://")) return showToast("Telegram doesn't seem to be installed here.");
      return attempt(openUrl(/^https?:/i.test(trimmed) ? trimmed : `https://${trimmed}`));
    }
  }
}

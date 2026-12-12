// What the Telegram buttons, "Open in Telegram" and "Open in WhatsApp" do. Kept out of the components so the message
// menu, the buttons and Top messages share it.

import { openUrl } from "@tauri-apps/plugin-opener";
import { core } from "./core";
import { showError, showText, showToast } from "./overlays";
import { session } from "./session";
import { isTelegramLink, whatsAppTargets, type PressAnswer, type TgButton } from "./telegram";

/** Opens a `tg://` link in Telegram's app. */
export async function openTelegramLink(link: string): Promise<void> {
  if (!isTelegramLink(link)) return;
  try {
    await openUrl(link);
  } catch {
    showError("Telegram doesn't seem to be installed here.");
  }
}

/** Opens a message in Telegram: the link from the extras, else the server's `/link`. */
export async function openInTelegram(roomId: string | null, eventId: string | null): Promise<void> {
  if (!roomId || !eventId) return;
  try {
    const link = session.telegramExtras[eventId]?.link ?? (await core.telegramLink(roomId, eventId));
    if (!link) {
      showError("omnia's server doesn't have a Telegram link for this message.");
      return;
    }
    await openTelegramLink(link);
  } catch (e) {
    showError(e);
  }
}

/** Opens WhatsApp: WhatsApp Desktop (at the person, for a DM) if it can be opened, else WhatsApp Web. */
export async function openInWhatsApp(roomId: string | null): Promise<void> {
  const waMe = roomId ? await core.whatsappLink(roomId).catch(() => null) : null;
  for (const target of whatsAppTargets(waMe)) {
    try {
      await openUrl(target);
      return;
    } catch {
      // Not installed: try the next one.
    }
  }
  showError("Couldn't open WhatsApp.");
}

/** Shows a bot's answer to a pressed button: briefly, or as a dialog if the bot asked for one; opens its link. */
export function showPressAnswer(answer: PressAnswer) {
  if (answer.message) {
    if (answer.alert) showText({ title: "Telegram", text: answer.message });
    else showToast(answer.message);
  }
  if (answer.url && /^https?:\/\//i.test(answer.url)) openUrl(answer.url).catch(showError);
}

/** Does what a bot button says. `eventId` is the message it is under. */
export async function pressButton(button: TgButton, roomId: string | null, eventId: string): Promise<void> {
  const gen = session.generation();
  try {
    switch (button.type) {
      case "url":
        if (button.url && /^https?:\/\//i.test(button.url)) await openUrl(button.url);
        else if (isTelegramLink(button.url)) await openTelegramLink(button.url!);
        break;
      case "copy":
        if (button.copy) {
          await navigator.clipboard.writeText(button.copy);
          showToast("Copied");
        }
        break;
      case "text":
        if (gen !== null) await core.sendText(gen, button.text);
        break;
      case "callback":
        if (gen !== null && button.data) showPressAnswer(await core.pressTelegramButton(gen, eventId, button.data));
        break;
      default:
        await openInTelegram(roomId, eventId);
    }
  } catch (e) {
    showError(e);
  }
}

/** The chat list's row for a room (a merged chat's other rooms too). */
export function chatRowOf(roomId: string | null) {
  return roomId ? session.rooms.find((r) => r.roomId === roomId || r.mergedRoomIds.includes(roomId)) : undefined;
}

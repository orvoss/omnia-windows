import { For, Show } from "solid-js";
import type { EventEntry } from "../lib/core";
import { session } from "../lib/session";
import { isTooLargeNotice, isWhatsAppPoll } from "../lib/telegram";
import { openInTelegram, openInWhatsApp, pressButton } from "../lib/telegramActions";
import { shownButtonText } from "../lib/translation";
import "./TelegramButtons.css";

/**
 * What goes under a bridged message's bubble: a Telegram bot's buttons (rows of them), the "Open in Telegram" button
 * of a "Too large file" notice and the "Open in WhatsApp" button of a WhatsApp poll. (A channel post's comments are in
 * its bubble: `TelegramPostFooter`.)
 */
export function TelegramButtons(props: { entry: EventEntry; roomId: string | null }) {
  const eventId = () => props.entry.eventId;
  const rows = () => (eventId() ? (session.telegramExtras[eventId()!]?.buttons ?? []) : []);
  return (
    <>
      <Show when={rows().length > 0}>
        <div class="tg-buttons">
          <For each={rows()}>
            {(row) => (
              <div class="tg-button-row">
                <For each={row}>
                  {(button) => (
                    <button class="tg-button" title={button.type === "url" ? (button.url ?? "") : undefined} onClick={() => pressButton(button, props.roomId, eventId()!)}>
                      {shownButtonText(props.roomId, button.text)}
                    </button>
                  )}
                </For>
              </div>
            )}
          </For>
        </div>
      </Show>
      <Show when={isTooLargeNotice(props.entry) && eventId()}>
        <div class="tg-button-row">
          <button class="tg-button" onClick={() => openInTelegram(props.roomId, eventId())}>
            Open in Telegram
          </button>
        </div>
      </Show>
      <Show when={isWhatsAppPoll(props.entry)}>
        <div class="tg-button-row">
          <button class="tg-button" onClick={() => openInWhatsApp(props.roomId)}>
            Open in WhatsApp
          </button>
        </div>
      </Show>
    </>
  );
}

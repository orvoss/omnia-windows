import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { clock } from "../lib/format";
import { jumpToMessage } from "../lib/jump";
import { TOP_PERIODS, rankedByReactions, withTelegramTop } from "../lib/telegram";
import { closeTopMessages, loadedEvents, setTopPeriod, stopLoadingTop, topMessages } from "../lib/topMessages";
import { openTelegramLink } from "../lib/telegramActions";
import { Icon } from "./Icon";
import "./TopMessages.css";

/** Top messages: the open chat's messages with the most reactions in a period. Click one to find it in the chat. */
export function TopMessages() {
  const events = createMemo(() => (topMessages.shown() ? loadedEvents() : []));
  const ranked = createMemo(() => withTelegramTop(rankedByReactions(events(), topMessages.since()), topMessages.telegramTop()));
  const oldest = () => events().reduce<number | null>((min, e) => (min === null || e.timestamp < min ? e.timestamp : min), null);
  const busy = () => (topMessages.loading() && !topMessages.telegramCoversAll()) || topMessages.telegramLoading();

  const status = () => {
    const back = oldest() !== null ? new Date(oldest()!).toLocaleDateString() : null;
    if (topMessages.problem()) return topMessages.problem()!;
    if (topMessages.telegramCoversAll()) return "Ranked by Telegram's own counts.";
    if (topMessages.loading() && back) return `Looking back to ${back}…`;
    if (topMessages.reachedStart()) return "Checked the whole chat.";
    return back ? `Checked back to ${back}.` : "";
  };

  function onKey(e: KeyboardEvent) {
    if (topMessages.shown() && e.key === "Escape") {
      e.stopPropagation();
      closeTopMessages();
    }
  }
  createEffect(() => {
    if (!topMessages.shown()) return;
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });

  function pick(eventId: string | null) {
    if (!eventId) return;
    closeTopMessages();
    jumpToMessage(eventId);
  }

  return (
    <Show when={topMessages.shown()}>
      <div class="top-backdrop" onClick={closeTopMessages}>
        <div class="top-panel" role="dialog" aria-label="Top messages" onClick={(e) => e.stopPropagation()}>
          <header class="top-header">
            <h2>Top messages</h2>
            <button class="icon-button" aria-label="Close" onClick={closeTopMessages}>
              <Icon name="close" size={20} />
            </button>
          </header>
          <div class="top-periods">
            <For each={TOP_PERIODS}>
              {(p) => (
                <button class="filter-chip" classList={{ on: topMessages.period() === p.period }} onClick={() => setTopPeriod(p.period)}>
                  {p.label}
                </button>
              )}
            </For>
          </div>
          <div class="top-status">
            <span>{status()}</span>
            <Show when={topMessages.loading() && !topMessages.telegramCoversAll()}>
              <button class="link-button" onClick={stopLoadingTop}>
                Stop
              </button>
            </Show>
          </div>
          <div class="top-list">
            <Show when={ranked().length === 0 && !busy()}>
              <p class="top-none">No messages with reactions in this time.</p>
            </Show>
            <For each={ranked()}>
              {(m) => (
                <div class="top-row" classList={{ clickable: m.eventId !== null }} onClick={() => pick(m.eventId)}>
                  <div class="top-row-head">
                    <span class="top-sender">{m.senderName}</span>
                    <span class="top-date">{new Date(m.timestamp).toLocaleDateString()} {clock(m.timestamp)}</span>
                  </div>
                  <div class="top-preview">{m.preview}</div>
                  <div class="top-row-foot">
                    <span class="top-reactions">{m.reactions.map(([emoji, n]) => `${emoji} ${n}`).join("   ")}</span>
                    <Show when={m.telegramLink}>
                      {(link) => (
                        <button
                          class="link-button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void openTelegramLink(link());
                          }}
                        >
                          Open in Telegram
                        </button>
                      )}
                    </Show>
                  </div>
                </div>
              )}
            </For>
          </div>
        </div>
      </div>
    </Show>
  );
}

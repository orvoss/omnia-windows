import { Show, createEffect, createSignal, on } from "solid-js";
import { bannerTitle, clampBanner, nextBanner } from "../lib/details";
import { jumpToMessage } from "../lib/jump";
import { showPane } from "../lib/panes";
import { pinnedMessages } from "../lib/pinned";
import { Icon } from "./Icon";

/** The latest pinned message at the top of the chat, like Element X. A click jumps to it and moves on to the next
 * older pin, round to the newest again; the list button opens them all. */
export function PinnedBanner() {
  const [shown, setShown] = createSignal(0);
  createEffect(on(() => pinnedMessages().length, (count, before) => setShown(clampBanner(shown(), count, count > (before ?? 0))), { defer: false }));
  const pin = () => pinnedMessages()[shown()];

  return (
    <Show when={pin()}>
      {(p) => (
        <div class="pinned-banner">
          <button
            class="pinned-main"
            onClick={() => {
              jumpToMessage(p().eventId);
              setShown(nextBanner(shown(), pinnedMessages().length));
            }}
          >
            <Icon name="pin" size={16} />
            <span class="pinned-text">
              <span class="pinned-title">{bannerTitle(shown(), pinnedMessages().length)}</span>
              <span class="pinned-line">
                {p().senderName}: {p().text}
              </span>
            </span>
          </button>
          <button class="icon-button" aria-label="All pinned messages" title="All pinned messages" onClick={() => showPane({ kind: "pinned" })}>
            <Icon name="more" size={18} />
          </button>
        </div>
      )}
    </Show>
  );
}

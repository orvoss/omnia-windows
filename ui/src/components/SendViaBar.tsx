import { For, Show } from "solid-js";
import { core } from "../lib/core";
import { sendViaBarShown, sendViaChips, showNetworks, showSendViaBar, toggleShowNetworks } from "../lib/merged";
import { attempt } from "../lib/overlays";
import { session } from "../lib/session";
import { NetworkBadge } from "./NetworkBadge";
import "./SendViaBar.css";

/**
 * Above the composer of a merged chat: which of its rooms new messages go to, and a chip to show or hide the network
 * badges beside the messages. Picking a room asks the core, which answers with a new `sendVia` event.
 */
export function SendViaBar() {
  const choose = (roomId: string) => {
    const gen = session.generation();
    if (gen !== null) attempt(core.selectSendRoom(gen, roomId));
  };
  return (
    <Show when={sendViaBarShown(session.sendVia(), showSendViaBar()) && session.sendVia()}>
      {(sendVia) => (
        <div class="send-via" role="group" aria-label="Send via">
          <span class="send-via-label">Send via</span>
          <button
            type="button"
            class="send-via-chip toggle"
            classList={{ on: showNetworks() }}
            aria-pressed={showNetworks()}
            onClick={toggleShowNetworks}
          >
            Show networks
          </button>
          <For each={sendViaChips(sendVia())}>
            {(chip) => (
              <button type="button" class="send-via-chip" classList={{ on: chip.selected }} aria-pressed={chip.selected} onClick={() => choose(chip.roomId)}>
                <Show when={chip.network}>{(network) => <NetworkBadge network={network()} size={18} outline={false} />}</Show>
                {chip.label}
              </button>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

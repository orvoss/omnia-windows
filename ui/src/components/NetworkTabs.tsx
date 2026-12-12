import { For, Show, createMemo, createResource } from "solid-js";
import { core, type ChatRow } from "../lib/core";
import { chatTabs, personEntry } from "../lib/people";
import { openRoom, session } from "../lib/session";
import { wheelScrollsSideways } from "../lib/sideScroll";
import { NetworkBadge } from "./NetworkBadge";
import "./ContactCard.css";

/**
 * A bar under the chat header: when the open chat belongs to a person with two or more chats (in any view), a tab per chat
 * ("WhatsApp", "Telegram"); a click opens that chat in place. In People the list already knows the person; elsewhere the
 * core is asked (once per chat opened, and again when the list's size or the user's contacts change).
 */
export function NetworkTabs(props: { room: ChatRow }) {
  const listed = createMemo(() => personEntry(session.rooms, props.room.roomId)?.person ?? null);
  const [asked] = createResource(
    () => (!listed() && !props.room.folder && !props.room.invited ? ([props.room.roomId, session.rooms.length, JSON.stringify(session.settings.contacts ?? null)] as const) : null),
    ([room]) => core.personOf(room).catch(() => null),
  );
  const tabs = createMemo(() => chatTabs(listed() ?? asked.latest ?? null, session.openRoomId()));
  return (
    <Show when={tabs()}>
      {(list) => (
        <div class="chat-tabs" ref={wheelScrollsSideways} role="tablist" aria-label="Chats with this person">
          <For each={list()}>
            {(tab) => (
              <button
                class="chat-tab"
                classList={{ current: tab.current }}
                role="tab"
                aria-selected={tab.current}
                title={tab.label}
                onClick={() => !tab.current && openRoom(tab.roomId).catch((e) => console.warn(e))}
              >
                <Show when={tab.networks[0]}>{(network) => <NetworkBadge network={network()} size={16} outline={false} />}</Show>
                {tab.label}
              </button>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

import { onEscape } from "../lib/overlays";
import { For, Show, createResource, createSignal } from "solid-js";
import { core, errorText } from "../lib/core";
import { addSkipped, canMerge, readSkipped, roomsToMerge } from "../lib/mergeReview";
import { chatNetworks } from "../lib/merged";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";

/**
 * "Find chats to merge" (from the list's ⋮ menu; the phone's profile menu item): groups of chats on different networks
 * that look like one person, each with tick boxes, Merge (one write) and "Not the same" (kept on this computer).
 */
export function MergeReview(props: { onClose: () => void }) {
  const [skipped, setSkipped] = createSignal(readSkipped());
  const [groups, { refetch }] = createResource(skipped, (list) => core.mergeReview(list));
  // The chats the user unticked; they're left out when their group is merged.
  const [unticked, setUnticked] = createSignal<ReadonlySet<string>>(new Set());
  // Groups being merged, left out until the merged chats have come back from the server.
  const [merging, setMerging] = createSignal<ReadonlySet<string>>(new Set());
  const [error, setError] = createSignal<string | null>(null);
  const shown = () => (groups() ?? []).filter((g) => !merging().has(g.key));

  function toggle(room: string) {
    const next = new Set(unticked());
    if (!next.delete(room)) next.add(room);
    setUnticked(next);
  }

  async function merge(key: string) {
    const group = groups()?.find((g) => g.key === key);
    if (!group || !canMerge(group, unticked())) return;
    setError(null);
    setMerging(new Set([...merging(), key]));
    try {
      await core.changeSettings({ type: "mergeAll", rooms: roomsToMerge(group, unticked()) });
      refetch();
    } catch (e) {
      setMerging(new Set([...merging()].filter((k) => k !== key)));
      setError(errorText(e));
    }
  }

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <div class="dialog picker merge-review" role="dialog" aria-label="Find chats to merge" onKeyDown={onEscape(props.onClose)}>
        <header class="spaces-header">
          <h2>Find chats to merge</h2>
        </header>
        <p class="merge-review-note">
          Chats on different networks that look like the same person. Untick any that aren't, then merge. Duplicate chats on one network aren't
          listed.
        </p>
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="picker-list">
          <Show when={groups.loading && !groups()}>
            <p>Loading…</p>
          </Show>
          <Show when={groups.error}>
            <p class="error">{errorText(groups.error)}</p>
          </Show>
          <Show when={groups() && shown().length === 0}>
            <p>No chats to merge found.</p>
          </Show>
          <For each={shown()}>
            {(group) => (
              <section class="merge-group">
                <For each={group.chats}>
                  {(chat) => {
                    const main = chat.roomIds[0];
                    return (
                      <label class="picker-row merge-row">
                        <input type="checkbox" checked={!unticked().has(main)} onChange={() => toggle(main)} />
                        <Avatar id={chat.room.id} name={chat.room.name} avatar={chat.room.avatar} size={32} networks={chatNetworks(chat.room)} />
                        <span class="picker-name">{chat.room.name}</span>
                      </label>
                    );
                  }}
                </For>
                <div class="merge-actions">
                  <button
                    type="button"
                    class="button quiet"
                    onClick={() => {
                      setSkipped(addSkipped(group.key));
                    }}
                  >
                    Not the same
                  </button>
                  <button type="button" class="button" disabled={!canMerge(group, unticked())} onClick={() => merge(group.key)}>
                    <Icon name="check" size={16} /> Merge
                  </button>
                </div>
              </section>
            )}
          </For>
        </div>
        <div class="dialog-buttons">
          <button type="button" class="button" onClick={props.onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}

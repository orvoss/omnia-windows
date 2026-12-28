import { For, Show } from "solid-js";
import type { ListFilter } from "../lib/core";
import { clearFilters, session, toggleFilter } from "../lib/session";
import { Icon } from "./Icon";
import { wheelScrollsSideways } from "../lib/sideScroll";
import "./ListFilters.css";

/** The filter chips, in the phone's order (Element's, with "Rooms" called Groups and favourites called Pinned). */
export const FILTERS: { filter: ListFilter; name: string }[] = [
  { filter: "unread", name: "Unread" },
  { filter: "people", name: "People" },
  { filter: "groups", name: "Groups" },
  { filter: "favourites", name: "Pinned" },
];

/** The chips above the chat list; several can be on, and a chat must match all of them. */
export function ListFilters() {
  const on = (filter: ListFilter) => session.selection().filters.includes(filter);
  return (
    <div class="list-filters" ref={wheelScrollsSideways} role="toolbar" aria-label="Filters">
      <Show when={session.selection().filters.length > 0}>
        <button class="filter-chip clear" aria-label="Clear filters" title="Clear filters" onClick={clearFilters}>
          <Icon name="close" size={16} />
        </button>
      </Show>
      <For each={FILTERS}>
        {(entry) => (
          <button class="filter-chip" classList={{ on: on(entry.filter) }} aria-pressed={on(entry.filter)} onClick={() => toggleFilter(entry.filter)}>
            {entry.name}
          </button>
        )}
      </For>
    </div>
  );
}

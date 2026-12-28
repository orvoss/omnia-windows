// Whether the filter chips show above the chat list: the header's filter button (kept on this computer, localStorage).
// They always show while one is on, so a filtered list never looks like the whole one.

import { createSignal } from "solid-js";
import { clearFilters, session } from "./session";

const KEY = "omnia.filtersShown";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

const [chosen, setChosen] = createSignal(read());

export const filtersShown = () => chosen() || session.selection().filters.length > 0;

/** Shows the chips, or hides them and turns off the ones that are on. */
export function toggleFiltersShown() {
  const next = !filtersShown();
  setChosen(next);
  if (!next && session.selection().filters.length > 0) clearFilters();
  try {
    localStorage.setItem(KEY, next ? "1" : "0");
  } catch {
    // Not kept; it still applies until omnia restarts.
  }
}

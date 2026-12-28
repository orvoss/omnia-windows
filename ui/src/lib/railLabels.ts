// Whether the rail names its views and networks beside their icons (kept on this computer, localStorage). The
// `rail-labels` class on the page's root widens it (theme/tokens.css); a narrow window keeps the icons only.

import { createSignal } from "solid-js";

const KEY = "omnia.railLabels";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

const [shown, setShown] = createSignal(read());
const apply = (on: boolean) => document.documentElement.classList.toggle("rail-labels", on);
apply(shown());

export const railLabels = shown;

export function setRailLabels(on: boolean) {
  // The class first: what follows the signal measures the rail (ListResizer.tsx).
  apply(on);
  setShown(on);
  try {
    localStorage.setItem(KEY, on ? "1" : "0");
  } catch {
    // Not kept; it still applies until omnia restarts.
  }
}

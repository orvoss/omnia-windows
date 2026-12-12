// The composer's settings that are this computer's own (kept in localStorage).

import { createSignal } from "solid-js";

const FORMAT_BUTTON = "omnia.formatButton";

function read(key: string): boolean {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

const [formatButton, setFormatButtonSignal] = createSignal(read(FORMAT_BUTTON));

/** Whether the composer shows the text formatting button ("Aa"); off unless turned on in Settings. The shortcuts
 * (Ctrl+B, Ctrl+I, ...) work either way. */
export { formatButton };

export function setFormatButton(on: boolean) {
  setFormatButtonSignal(on);
  try {
    localStorage.setItem(FORMAT_BUTTON, on ? "1" : "0");
  } catch {
    // Not kept past this run; it still applies now.
  }
}

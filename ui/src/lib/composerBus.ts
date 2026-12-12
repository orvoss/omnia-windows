// How other parts of the window put text into the composer (the message menu's Quote), without the composer
// being their parent.

import { createSignal } from "solid-js";

const [request, setRequest] = createSignal<{ text: string; n: number } | null>(null);
let counter = 0;

/** The text waiting to be inserted at the composer's cursor; the composer clears it with `consumeInsert`. */
export const composerInsert = request;

/** Asks the composer to insert `text` at its cursor (on a line of its own). */
export function insertIntoComposer(text: string) {
  setRequest({ text, n: ++counter });
}

export function consumeInsert() {
  setRequest(null);
}

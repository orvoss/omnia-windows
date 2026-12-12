// Jumping to a message of the open chat from outside the timeline (the pinned banner, the pinned and polls lists).
// The Timeline registers how while it is shown.

type Jumper = (eventId: string) => void;
let jumper: Jumper | null = null;

/** The Timeline says how to jump; returns a function to call when it goes away. */
export function registerJumper(fn: Jumper): () => void {
  jumper = fn;
  return () => {
    if (jumper === fn) jumper = null;
  };
}

/** Scrolls the open chat to a message and marks it for a moment (a toast if it isn't loaded). */
export function jumpToMessage(eventId: string) {
  jumper?.(eventId);
}

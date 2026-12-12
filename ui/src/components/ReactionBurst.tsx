import { For, Show, createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import type { EventEntry } from "../lib/core";
import {
  burstDuration,
  burstStyleOf,
  claimBurst,
  googleEmojiUrl,
  isFresh,
  particleGlyph,
  particlesFor,
  reactionAnimation,
  releaseBurst,
  seedOf,
  type BurstStyle,
  type Particle,
} from "../lib/reactionBurst";
import "./ReactionBurst.css";

export type Burst = {
  emoji: string;
  style: BurstStyle;
  /** Google's animation for the emoji (the Google style), else null for omnia's own. */
  google: string | null;
  durationMs: number;
  particles: Particle[];
};

/** The delay before it plays, as the phone's, so the row is settled and the reaction has landed. */
const START_DELAY_MS = 200;

/**
 * The animation for `entry`'s newest reaction while it plays, else null. Played once per reaction (emoji and sender),
 * only while it's under two minutes old.
 */
export function createReactionBurst(entry: () => EventEntry): () => Burst | null {
  const [burst, setBurst] = createSignal<Burst | null>(null);
  const newest = createMemo(() => entry().newestReaction ?? null, null, {
    equals: (a, b) => a?.key === b?.key && a?.sender === b?.sender,
  });
  createEffect(() => {
    const reaction = newest();
    const e = untrack(entry);
    const eventId = e.eventId;
    if (!reaction || !eventId || e.deleted || !isFresh(reaction, Date.now()) || !claimBurst(eventId, reaction)) return;
    const style = burstStyleOf(reaction.key);
    const google = untrack(reactionAnimation) === "google" ? googleEmojiUrl(reaction.key) : null;
    const next: Burst = {
      emoji: reaction.key,
      style,
      google,
      durationMs: burstDuration(style, google !== null),
      particles: particlesFor(style, seedOf(`${eventId}${reaction.key}${reaction.sender}`)),
    };
    let finished = false;
    let stopTimer: number | undefined;
    const startTimer = window.setTimeout(() => {
      setBurst(next);
      stopTimer = window.setTimeout(() => {
        finished = true;
        setBurst((now) => (now === next ? null : now));
      }, next.durationMs);
    }, START_DELAY_MS);
    onCleanup(() => {
      window.clearTimeout(startTimer);
      window.clearTimeout(stopTimer);
      setBurst((now) => (now === next ? null : now));
      // Stopped before it finished (the message left, or another reaction came): it may play again.
      if (!finished) releaseBurst(eventId, reaction);
    });
  });
  return burst;
}

/** The big emoji and its particles, centred on the bubble and free to spill past it. Decorative only. */
export function ReactionBurst(props: { burst: Burst }) {
  const [google, setGoogle] = createSignal(props.burst.google);
  const b = () => props.burst;
  const glyph = () => particleGlyph(b().style, b().emoji);
  const duration = () => `${b().durationMs}ms`;
  return (
    <div class="burst" aria-hidden="true" style={{ "--burst-length": duration() }}>
      <Show
        when={google()}
        fallback={
          <>
            <Show when={b().style === "wow"}>
              <span class="burst-ring" />
            </Show>
            <Show when={b().style === "angry"}>
              <span class="burst-glow" />
            </Show>
            <For each={b().particles}>
              {(p) => (
                <span
                  class="burst-particle"
                  classList={{ shape: !glyph(), [b().style]: true }}
                  style={{
                    "--dx": `${p.dx}px`,
                    "--dy": `${p.dy}px`,
                    "--mx": `${p.mx}px`,
                    "--my": `${p.my}px`,
                    "--delay": `${p.delay * b().durationMs}ms`,
                    "--life": `${p.life * b().durationMs}ms`,
                    "--spin": `${p.wobble * 360}deg`,
                    "--size": `${1 + 0.15 * p.wobble}`,
                    ...(p.color ? { "--colour": p.color } : {}),
                  }}
                >
                  {glyph()}
                </span>
              )}
            </For>
            <span class="burst-hero" classList={{ [b().style]: true }}>
              {b().emoji}
            </span>
          </>
        }
      >
        {(url) => <img class="burst-google" src={url()} alt="" onError={() => setGoogle(null)} />}
      </Show>
    </div>
  );
}

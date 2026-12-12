// The pure parts of omnia's video player (VideoPlayer.tsx), ported from omnia-android's OmniaVideoControls and
// OmniaVideoExtras.

/** How far the skip buttons, the arrow keys and a double-click on the sides jump. */
export const SKIP_SECONDS = 10;

/** The speeds the speed button steps through. */
export const SPEEDS = [1, 1.25, 1.5, 2, 0.5];

const SPEED_KEY = "omnia.videoSpeed";

/** The speed picked last time (kept on this computer), or 1× when none is saved or the saved one isn't a known speed. */
export function loadVideoSpeed(): number {
  try {
    const raw = localStorage.getItem(SPEED_KEY);
    if (raw === null) return 1;
    const speed = Number(raw);
    return SPEEDS.includes(speed) ? speed : 1;
  } catch {
    return 1;
  }
}

/** Remembers the speed picked, for the next video. */
export function saveVideoSpeed(speed: number): void {
  try {
    localStorage.setItem(SPEED_KEY, String(speed));
  } catch {
    // Storage is full or blocked: the speed just isn't remembered.
  }
}

/** The speeds a voice message or audio file steps through (the speed pill on its player). */
export const AUDIO_SPEEDS = [1, 1.5, 2];

const AUDIO_SPEED_KEY = "omnia.audioSpeed";

/** The next audio speed after `speed`, back to 1× after the last (or when `speed` isn't one of them). */
export function nextAudioSpeed(speed: number): number {
  const at = AUDIO_SPEEDS.indexOf(speed);
  return at < 0 ? 1 : AUDIO_SPEEDS[(at + 1) % AUDIO_SPEEDS.length];
}

/** The audio speed picked last time (kept on this computer), or 1× when none is saved or it isn't a known speed. */
export function loadAudioSpeed(): number {
  try {
    const raw = localStorage.getItem(AUDIO_SPEED_KEY);
    if (raw === null) return 1;
    const speed = Number(raw);
    return AUDIO_SPEEDS.includes(speed) ? speed : 1;
  } catch {
    return 1;
  }
}

/** Remembers the audio speed picked, for the next voice message. */
export function saveAudioSpeed(speed: number): void {
  try {
    localStorage.setItem(AUDIO_SPEED_KEY, String(speed));
  } catch {
    // Storage is full or blocked: the speed just isn't remembered.
  }
}

/** How fast a video plays while the mouse button is held on it. */
export const HOLD_SPEED = 2;

/** How long the mouse button must be held before it counts as holding (a shorter press is a click). */
export const HOLD_AFTER_MS = 350;

/** How long the controls stay after the last mouse movement while the video plays. */
export const HIDE_AFTER_MS = 3000;

export function nextSpeed(speed: number): number {
  return SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length];
}

/** "1×", "1.25×", "0.5×". */
export function formatSpeed(speed: number): string {
  return `${Number.isInteger(speed) ? speed : String(speed).replace(/0+$/, "")}×`;
}

/** Where `time` ends up after skipping by `delta` seconds, kept inside the video. */
export function skipTarget(time: number, delta: number, length: number): number {
  const end = Number.isFinite(length) && length > 0 ? length : Infinity;
  return Math.max(0, Math.min(end, time + delta));
}

/** Which third of a video `x` (from its left edge) is in: the sides skip on a double-click, the middle is full screen. */
export function thirdOf(x: number, width: number): "back" | "middle" | "forward" {
  if (width <= 0 || x < 0 || x > width) return "middle";
  return x < width / 3 ? "back" : x > (2 * width) / 3 ? "forward" : "middle";
}

/** `x` as a fraction of a bar that starts at `left` and is `width` wide, kept between 0 and 1. */
export function fractionOf(x: number, left: number, width: number): number {
  return width > 0 ? Math.max(0, Math.min(1, (x - left) / width)) : 0;
}

/** How much of the video is loaded, as the end of the loaded stretch that holds `time` (the video element's `buffered`). */
export function bufferedEnd(ranges: { length: number; start(i: number): number; end(i: number): number }, time: number): number {
  for (let i = 0; i < ranges.length; i++) {
    if (ranges.start(i) <= time + 0.5 && time <= ranges.end(i)) return ranges.end(i);
  }
  return time;
}

/** "2:05", "1:02:05": a position in a video. */
export function playerTime(seconds: number): string {
  const total = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

/** What a double-click skip shows: the side, and how far the clicks in a row have gone (same side keeps adding). */
export interface SkipFeedback {
  forward: boolean;
  seconds: number;
  id: number;
}

export function nextFeedback(previous: SkipFeedback | null, forward: boolean): SkipFeedback {
  const before = previous && previous.forward === forward ? previous.seconds : 0;
  return { forward, seconds: before + SKIP_SECONDS, id: (previous?.id ?? 0) + 1 };
}

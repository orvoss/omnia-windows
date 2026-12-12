// Reaction animations (omnia-android's `OmniaReactionBurst` and `OmniaReactionGoogle`): a new reaction pops its emoji
// over the message with an animation for its kind, like Google Messages. The kinds, the once-per-reaction rule and the
// particles are here; the look is `ReactionBurst.css`, the overlay `ReactionBurst.tsx`.

import { createSignal } from "solid-js";

export type BurstStyle = "love" | "laugh" | "wow" | "sad" | "angry" | "approve" | "fire" | "party" | "pop";

/** Only reactions younger than this play (so a chat opened just after a reaction plays it too). */
export const BURST_WINDOW_MS = 2 * 60_000;

const set = (s: string) => new Set(s.split(" "));
const LOVE = set("❤ 🧡 💛 💚 💙 💜 🖤 🤍 🤎 🩷 🩵 🩶 💕 💖 💗 💓 💞 💘 💝 ❣ 😍 🥰 😘 😻 ❤‍🔥 🫶");
const LAUGH = set("😂 🤣 😆 😹 😅 😁 😄 😃 😀 😝 😜");
const WOW = set("😮 😯 😲 😱 🤯 😳 🙀 👀 😦 😧");
const SAD = set("😢 😭 🥺 😞 😔 😿 💔 ☹ 🙁 😥 😪 🥲");
const ANGRY = set("😠 😡 🤬 👿 💢 😤 👎");
const APPROVE = set("👍 👏 🙌 💯 ✅ ✔ 👌 🤝 💪 🙏 🫡 🤙");
const FIRE = set("🔥 💥 ⚡ 🚀 ☄");
const PARTY = set("🎉 🥳 🎊 🎈 ✨ 🎂 🍾 🏆 🥂 🎆 🎇");

/** The emoji's code points, without the emoji presentation selector and skin tones (they don't change anything here). */
function codepoints(emoji: string): number[] {
  return [...emoji].map((c) => c.codePointAt(0)!).filter((cp) => cp !== 0xfe0f && !(cp >= 0x1f3fb && cp <= 0x1f3ff));
}

/** The animation for a reaction key. */
export function burstStyleOf(key: string): BurstStyle {
  const bare = String.fromCodePoint(...codepoints(key));
  if (LOVE.has(bare)) return "love";
  if (LAUGH.has(bare)) return "laugh";
  if (WOW.has(bare)) return "wow";
  if (SAD.has(bare)) return "sad";
  if (ANGRY.has(bare)) return "angry";
  if (APPROVE.has(bare)) return "approve";
  if (FIRE.has(bare)) return "fire";
  if (PARTY.has(bare)) return "party";
  return "pop";
}

/** The newest reaction on a message (the core's `newestReaction`). */
export type NewestReaction = { key: string; sender: string; timestamp: number };

/** Whether a reaction is new enough to play. */
export function isFresh(reaction: Pick<NewestReaction, "timestamp">, now: number): boolean {
  return now - reaction.timestamp <= BURST_WINDOW_MS;
}

const MAX_PLAYED = 500;
const played = new Set<string>();

// Keyed by the emoji and sender, not the timestamp: your own reaction's local echo is replaced by the server's copy,
// with another timestamp, while its animation plays.
const idOf = (eventId: string, r: Pick<NewestReaction, "key" | "sender">) => `${eventId}|${r.key}|${r.sender}`;

/** True the first time it's called for this reaction, so a message scrolling back into view doesn't play it again. */
export function claimBurst(eventId: string, reaction: Pick<NewestReaction, "key" | "sender">): boolean {
  const id = idOf(eventId, reaction);
  if (played.has(id)) return false;
  played.add(id);
  if (played.size > MAX_PLAYED) played.delete(played.values().next().value as string);
  return true;
}

/** Lets a reaction whose animation was stopped before it finished play again. */
export function releaseBurst(eventId: string, reaction: Pick<NewestReaction, "key" | "sender">) {
  played.delete(idOf(eventId, reaction));
}

/** How long the animation of `style` runs (ms); Google's runs 2 s. */
export function burstDuration(style: BurstStyle, google: boolean): number {
  if (google) return 2000;
  return style === "love" || style === "party" ? 1900 : style === "sad" ? 1800 : 1600;
}

// ---- Google's animated emoji

/** The animated Noto Emoji Google has, by file name (the codepoints, as Noto names them; the phone bundles the same). */
const GOOGLE_EMOJI = set(
  "1f37e 1f382 1f386 1f388 1f389 1f38a 1f3c6 1f440 1f44c 1f44d 1f44e 1f44f 1f47f 1f493 1f494 1f495 1f496 1f497 1f498 " +
    "1f499 1f49a 1f49b 1f49c 1f49d 1f49e 1f4a5 1f4aa 1f4af 1f525 1f5a4 1f600 1f601 1f602 1f603 1f604 1f605 1f606 1f60d " +
    "1f614 1f618 1f61c 1f61d 1f61e 1f620 1f621 1f622 1f624 1f625 1f626 1f627 1f62a 1f62d 1f62e 1f62f 1f631 1f632 1f633 " +
    "1f639 1f63b 1f63f 1f640 1f641 1f64c 1f64f 1f680 1f90d 1f90e 1f919 1f91d 1f923 1f92c 1f92f 1f942 1f970 1f972 1f973 " +
    "1f97a 1f9e1 1fa75 1fa76 1fa77 1fae1 1faf6 2604 2604_fe0f 2639 2639_fe0f 26a1 2705 2728 2763 2763_fe0f 2764 " +
    "2764_200d_1f525 2764_fe0f 2764_fe0f_200d_1f525",
);

/** Where Google serves its animated emoji (animated WebP). The app's CSP allows this host for images only. */
export const GOOGLE_EMOJI_HOST = "https://fonts.gstatic.com/s/e/notoemoji/latest";

/**
 * The names of Google's file for `emoji`, most likely first. Skin tones and the emoji presentation selector don't
 * change the name, as Noto names its files without skin tones and only keeps the selector where it's part of the emoji's
 * usual form (the red heart is `2764_fe0f`).
 */
export function googleEmojiNames(emoji: string): string[] {
  const cps = codepoints(emoji);
  if (cps.length === 0) return [];
  const hex = (list: number[]) => list.map((c) => c.toString(16)).join("_");
  const plain = hex(cps);
  const withSelector = hex([cps[0], 0xfe0f, ...cps.slice(1)]);
  return plain === withSelector ? [plain] : [plain, withSelector];
}

/** The URL of Google's animation for `emoji`, or null when it has none (the Classic one plays instead). */
export function googleEmojiUrl(emoji: string): string | null {
  const name = googleEmojiNames(emoji).find((n) => GOOGLE_EMOJI.has(n));
  return name ? `${GOOGLE_EMOJI_HOST}/${name}/512.webp` : null;
}

// ---- The setting

export type ReactionAnimation = "classic" | "google";
const KEY = "omnia.reactionAnimation";

function readSetting(): ReactionAnimation {
  try {
    return localStorage.getItem(KEY) === "google" ? "google" : "classic";
  } catch {
    return "classic";
  }
}

const [animation, setAnimationSignal] = createSignal<ReactionAnimation>(readSetting());

/** Which animation reactions play: omnia's own (Classic) or Google's animated emoji. Kept on this computer, not synced,
 * like the phone's. */
export const reactionAnimation = animation;

export function setReactionAnimation(style: ReactionAnimation) {
  setAnimationSignal(style);
  try {
    localStorage.setItem(KEY, style);
  } catch {
    // Not kept past this run; it still applies now.
  }
}

// ---- Particles

export type Particle = {
  /** Where it ends and passes half way, px from the emoji's centre. */
  dx: number;
  dy: number;
  mx: number;
  my: number;
  /** When it starts and how long it takes, as fractions of the animation. */
  delay: number;
  life: number;
  /** -1 to 1: size, sway and spin. */
  wobble: number;
  color: string | null;
};

const CONFETTI = ["#FF4D6D", "#FFC83D", "#3DD68C", "#4DA3FF", "#B57BFF", "#FF8A3D"];

function random(seed: number): () => number {
  let a = seed | 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function seedOf(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}

const COUNT: Record<BurstStyle, number> = { love: 7, laugh: 6, wow: 12, sad: 4, angry: 3, approve: 10, fire: 14, party: 26, pop: 6 };

/** The small things around the big emoji: hearts rising, tears thrown or falling, sparks, confetti. */
export function particlesFor(style: BurstStyle, seed: number): Particle[] {
  const rand = random(seed);
  const between = (a: number, b: number) => a + (b - a) * rand();
  const count = COUNT[style];
  return Array.from({ length: count }, (_, i) => {
    const spread = (2 * Math.PI * i) / count;
    const up = -Math.PI / 2;
    const angle =
      style === "love" || style === "fire"
        ? up + between(-0.6, 0.6)
        : style === "laugh"
          ? i % 2 === 0
            ? between(-2.7, -2.1)
            : between(-1.0, -0.4)
          : style === "party"
            ? up + between(-1.4, 1.4)
            : spread + between(-0.15, 0.15);
    const reach = between(0.6, 1);
    const delay =
      style === "love"
        ? 0.12 + i * 0.06
        : style === "laugh"
          ? 0.2 + Math.floor(i / 2) * 0.12
          : style === "sad"
            ? 0.3 + i * 0.13
            : style === "angry"
              ? 0.2 + i * 0.14
              : style === "fire"
                ? between(0.05, 0.55)
                : style === "party"
                  ? between(0.08, 0.16)
                  : 0.14;
    const wobble = between(-1, 1);
    const at = (life: number): [number, number] => {
      switch (style) {
        case "love":
        case "fire": {
          const rise = (style === "fire" ? 70 : 110) * reach;
          return [Math.cos(angle) * 30 * life + wobble * 8, -14 - rise * (1 - (1 - life) ** 2)];
        }
        case "laugh": {
          const v = 95 * reach;
          return [Math.cos(angle) * v * life, -6 + Math.sin(angle) * v * life + 120 * life * life];
        }
        case "sad":
          return [(angle % (2 * Math.PI) < Math.PI ? 10 : -10) + wobble * 3, 12 + 85 * life * life * reach];
        case "angry": {
          const a = up + ((((angle % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI)) - Math.PI) * 0.5;
          return [Math.cos(a) * 34, Math.sin(a) * 34];
        }
        case "party": {
          const v = 150 * reach;
          return [Math.cos(angle) * v * life, Math.sin(angle) * v * life + 140 * life * life];
        }
        default: {
          const d = (style === "approve" ? 30 + 34 * reach : 52 * reach) * (1 - (1 - life) ** 2);
          return [Math.cos(angle) * d, Math.sin(angle) * d];
        }
      }
    };
    const [dx, dy] = at(1);
    const [mx, my] = at(0.5);
    const life =
      style === "fire" ? 0.4 : style === "love" ? 0.55 : style === "party" ? 0.75 : style === "angry" ? 0.3 : style === "laugh" ? 0.42 : style === "sad" ? 0.4 : 0.5;
    const color =
      style === "party"
        ? CONFETTI[i % CONFETTI.length]
        : style === "fire"
          ? i % 3 === 0
            ? "#FFD54F"
            : "#FF7A1A"
          : style === "wow"
            ? i % 2 === 0
              ? "#FFC83D"
              : "#FFE9A6"
            : null;
    return { dx, dy, mx, my, delay, life, wobble, color };
  });
}

/** The emoji the particles are drawn as, or null when they're shapes. */
export function particleGlyph(style: BurstStyle, emoji: string): string | null {
  const startsWith = (...list: string[]) => list.some((s) => emoji.startsWith(s));
  switch (style) {
    case "love":
      return startsWith("😍", "🥰", "😘", "😻", "🫶") ? "❤️" : emoji;
    case "laugh":
    case "sad":
      return "💧";
    case "angry":
      return "💢";
    case "fire":
      return startsWith("🔥") ? "🔥" : null;
    case "pop":
      return emoji;
    default:
      return null;
  }
}

// Telegram-style translation of a chat: port of omnia-android's `presentOmniaTranslation` (messages/impl/omnia/
// OmniaTranslation.kt). The core translates (Telegram through omnia's server, then Gemini, cached on disk); this file
// decides what to ask for and when: the chat's other people's messages (and then their Telegram buttons), the ones on
// screen first, then the newest, in growing batches, two at a time. Messages picked one by one from their menu are
// translated too, in any chat, until omnia closes.

import { createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { core, type Content, type TimelineEntry } from "./core";

export type TranslationInfo = {
  rooms: string[];
  outgoing: Record<string, string>;
  offerDismissed: string[];
  target: string | null;
  targetLanguage: string;
  hasGeminiKey: boolean;
};

export type TranslationChange =
  | { type: "room"; room: string; on: boolean }
  | { type: "outgoing"; room: string; language: string | null }
  | { type: "dismissOffer"; room: string }
  | { type: "geminiKey"; key: string | null }
  | { type: "target"; language: string | null };

export type GeminiKeyProblem = "noKey" | "invalid" | "apiNotEnabled" | "notAllowed" | "limitReached" | "modelNotFound" | "noConnection" | "other";

/** What Google said when a Gemini key was tried (`core.checkGeminiKey`). */
export type GeminiKeyCheck =
  | { kind: "works"; translation: string }
  | { kind: "failed"; problem: GeminiKeyProblem; detail: string | null };

/** What the Settings dialog says about a key test (the phone's strings): the sentence, whether it's good news, and
 * Google's own message when it gave one. */
export function geminiCheckMessage(check: GeminiKeyCheck): { text: string; good: boolean; detail: string | null } {
  if (check.kind === "works") return { text: `✓ The key works. Gemini answered: ${check.translation}`, good: true, detail: null };
  const texts: Record<GeminiKeyProblem, string> = {
    noKey: "Paste a key to test it.",
    invalid:
      "✗ Google says this key isn't valid. Copy it again from aistudio.google.com/apikey with its copy button (it starts with AIza), or make a new one there.",
    apiNotEnabled:
      "✗ The key's Google Cloud project doesn't have the Gemini API (Generative Language API) turned on. Make a key in AI Studio instead, which turns it on for you.",
    notAllowed:
      "✗ This key isn't allowed to use Gemini. It may be restricted to other APIs or apps; in Google Cloud's Credentials page, allow the Generative Language API, or make a new key in AI Studio.",
    limitReached: "✓ The key is valid, but its free limit is used up for now. Gemini will translate again later.",
    modelNotFound: "✗ The key works, but Google doesn't offer the model omnia uses to it. omnia needs an update.",
    noConnection: "✗ Couldn't reach Google. Check the internet connection.",
    other: "✗ The test failed.",
  };
  return { text: texts[check.problem], good: check.problem === "limitReached", detail: check.detail?.trim() || null };
}

export type Engine = "telegram" | "gemini";
export type Translated = { text: string; sourceLanguage: string | null; engine: Engine | null };
export type TranslateAnswer = { results: (Translated | null)[]; problem: string | null };

/** The text of a message that translation covers: a text message's, or a file's caption (`omniaTranslatableText`). */
export function translatableText(content: Content): string | null {
  let text: string | null = null;
  switch (content.type) {
    case "text":
    case "emote":
    case "notice":
      text = content.body;
      break;
    case "image":
    case "video":
    case "audio":
    case "file":
      text = content.caption;
      break;
  }
  return text && text.trim() ? text : null;
}

/** Other people's texts, newest first, each once: what translating the chat covers. */
export function othersTexts(entries: readonly TimelineEntry[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (let i = entries.length - 1; i >= 0; i--) {
    const e = entries[i];
    if (e.kind !== "event" || e.own || e.deleted) continue;
    const text = translatableText(e.content);
    if (text && !seen.has(text)) {
      seen.add(text);
      out.push(text);
    }
  }
  return out;
}

/** Batch sizes, newest messages first: the few on screen go first and show quickly, then bigger batches. The last
 * size repeats (12: when Telegram can't translate, the next engine must answer within the timeout). */
export const TRANSLATE_BATCHES = [3, 8, 12];
/** Batches asked for at once. */
export const BATCHES_AT_ONCE = 2;
/** The chat's language is guessed from its latest messages... */
export const DETECT_MESSAGES = 30;
/** ...once there are at least this many. */
export const MIN_MESSAGES_TO_DETECT = 3;

/** The next batch: untried texts on screen first, then the newest. */
export function nextBatch(wanted: readonly string[], tried: ReadonlySet<string>, done: ReadonlyMap<string, unknown>, onScreen: ReadonlySet<string>, size: number): string[] {
  const untried = wanted.filter((t) => !tried.has(t) && !done.has(t));
  const first = untried.filter((t) => onScreen.has(t));
  return [...new Set([...first, ...untried])].slice(0, size);
}

/** Whether a chat in `chatLanguage` is in another language than the reader's (`en-AU` and `en` are the same). */
export function isOtherLanguage(chatLanguage: string | null, target: string): boolean {
  const base = (l: string) => l.split(/[-_]/)[0].toLowerCase();
  return chatLanguage !== null && base(chatLanguage) !== base(target);
}

/** The languages Settings offers to translate into (Telegram's and Gemini's common ones). */
export const TARGET_LANGUAGES = [
  "ar", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es", "et", "fa", "fi", "fr", "he", "hi", "hr", "hu", "id", "it",
  "ja", "ko", "lt", "lv", "ms", "nl", "no", "pl", "pt", "ro", "ru", "sk", "sl", "sr", "sv", "sw", "ta", "th", "tl", "tr",
  "uk", "ur", "vi", "zh",
];

/** A language's name in the reader's language ("Spanish"), else its code. */
export function languageName(code: string | null | undefined): string {
  if (!code) return "";
  try {
    return new Intl.DisplayNames([navigator.language], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

// ---- State ----

const [info, setInfo] = createSignal<TranslationInfo | null>(null);
export { info as translationInfo };

/** Every translation this window has had back: original text → translation (in the reader's language). */
const [translations, setTranslations] = createStore<Record<string, string>>({});
/** Texts asked for and answered (translated or not). */
const answered = new Map<string, boolean>();
/** Texts translated one at a time from their menu ("Translate"), until omnia closes. */
const [singles, setSingles] = createSignal<ReadonlySet<string>>(new Set());

export async function loadTranslationInfo() {
  try {
    setInfo(await core.translationInfo());
  } catch {
    setInfo(null);
  }
}

export async function changeTranslation(change: TranslationChange) {
  setInfo(await core.changeTranslation(change));
}

export function resetTranslation() {
  setInfo(null);
  setSingles(new Set<string>());
}

export function isRoomTranslated(room: string | null): boolean {
  return room !== null && (info()?.rooms.includes(room) ?? false);
}

export function outgoingLanguage(room: string | null): string | null {
  return (room && info()?.outgoing[room]) || null;
}

export function isSingle(text: string): boolean {
  return singles().has(text);
}

export function setSingle(text: string, on: boolean) {
  const next = new Set(singles());
  if (on) next.add(text);
  else next.delete(text);
  setSingles(next);
  if (on) chat.wake();
}

/** The texts the open chat is translating now (its others' messages when it's translated, and the ones picked). */
const [wantedNow, setWantedNow] = createSignal<ReadonlySet<string>>(new Set());

/** What a text shows: its translation, `"pending"` while it's being translated, or `null` (the original). Your own
 * messages only when picked one by one. */
export function shownTranslation(room: string | null, text: string | null | undefined, own: boolean): string | "pending" | null {
  if (!text) return null;
  void chatTranslation.version; // `answered` isn't reactive; answers bump this.
  const single = singles().has(text);
  if (!single && (own || !isRoomTranslated(room))) return null;
  const t = translations[text];
  if (t !== undefined) return t;
  return !answered.has(text) && wantedNow().has(text) ? "pending" : null;
}

/** A Telegram button's text in a translated chat (a reply keyboard's button still sends its own text). */
export function shownButtonText(room: string | null, text: string): string {
  return (isRoomTranslated(room) && translations[text]) || text;
}

// ---- The open chat ----

type ChatState = {
  room: string | null;
  chatLanguage: string | null;
  /** How many of the chat's messages were asked for, and what translated the last ones. */
  asked: number;
  translated: number;
  engine: Engine | null;
  problem: string | null;
  /** Bumped when an answer comes back, for what shows `answered`. */
  version: number;
};

const [state, setState] = createStore<ChatState>({ room: null, chatLanguage: null, asked: 0, translated: 0, engine: null, problem: null, version: 0 });
export const chatTranslation = state;

/** Pending texts on screen (with how many times each is shown): they go first. */
const onScreen = new Map<string, number>();

export function setShown(text: string, shown: boolean) {
  const n = (onScreen.get(text) ?? 0) + (shown ? 1 : -1);
  if (n > 0) onScreen.set(text, n);
  else onScreen.delete(text);
}

const chat = (() => {
  let entries: () => readonly TimelineEntry[] = () => [];
  let buttonTexts: () => readonly string[] = () => [];
  let running = 0;
  let batches = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let generation = 0;
  const tried = new Set<string>();

  function wanted(): { all: string[]; buttonsOnly: Set<string> } {
    const room = state.room;
    const list = entries();
    const texts = othersTexts(list);
    const allTexts = new Set(list.flatMap((e) => (e.kind === "event" ? [translatableText(e.content)].filter((t): t is string => !!t) : [])));
    const buttonsOnly = new Set(buttonTexts().filter((t) => !allTexts.has(t)));
    const on = isRoomTranslated(room);
    const picked = [...singles()].filter((t) => allTexts.has(t));
    return { all: [...new Set([...(on ? [...texts, ...buttonsOnly] : []), ...picked])], buttonsOnly };
  }

  function schedule() {
    if (timer === null) timer = setTimeout(pump, 300);
  }

  function pump() {
    timer = null;
    const mine = generation;
    setWantedNow(new Set(wanted().all));
    while (running < BATCHES_AT_ONCE) {
      const { all, buttonsOnly } = wanted();
      const size = TRANSLATE_BATCHES[Math.min(batches, TRANSLATE_BATCHES.length - 1)];
      const batch = nextBatch(all, tried, answered, new Set(onScreen.keys()), size);
      if (batch.length === 0) {
        // Caught up: what loads next is on screen, so it starts small.
        if (running === 0) batches = 0;
        return;
      }
      batch.forEach((t) => tried.add(t));
      batches++;
      running++;
      setState("asked", [...tried].filter((t) => !buttonsOnly.has(t)).length);
      core
        .translate(batch, null)
        .then(
          (answer) => {
            setTranslations(
              produce((map) => {
                answer.results.forEach((r, i) => {
                  if (r) map[batch[i]] = r.text;
                });
              }),
            );
            batch.forEach((t, i) => answered.set(t, answer.results[i] !== null));
            if (mine !== generation) return;
            const engine = answer.results.find((r) => r?.engine)?.engine ?? null;
            setState(
              produce((s) => {
                if (engine) s.engine = engine;
                s.problem = answer.problem;
                s.translated = [...tried].filter((t) => translations[t] !== undefined && !buttonsOnly.has(t)).length;
                s.version++;
              }),
            );
          },
          // Not a .catch: an error while the page redraws mustn't count as the translation failing.
          (e) => {
            batch.forEach((t) => answered.set(t, false));
            if (mine === generation) setState(produce((s) => { s.problem = String(e); s.version++; }));
          },
        )
        .finally(() => {
          running--;
          schedule();
        });
    }
  }

  async function detect(room: string) {
    const texts = othersTexts(entries());
    if (texts.length < MIN_MESSAGES_TO_DETECT || state.chatLanguage !== null) return;
    const language = await core.detectLanguage(texts.slice(0, DETECT_MESSAGES)).catch(() => null);
    if (state.room === room && language) setState("chatLanguage", language);
  }

  return {
    /** A chat opened (or `null`: none is). */
    open(room: string | null, timeline: () => readonly TimelineEntry[], buttons: () => readonly string[]) {
      generation++;
      entries = timeline;
      buttonTexts = buttons;
      tried.clear();
      batches = 0;
      onScreen.clear();
      setState({ room, chatLanguage: null, asked: 0, translated: 0, engine: null, problem: null, version: 0 });
    },
    /** The timeline changed (or translation was turned on): ask for what's new. */
    changed() {
      if (state.room) void detect(state.room);
      schedule();
    },
    wake: schedule,
  };
})();

export const openChatTranslation = chat.open;
export const chatTimelineChanged = chat.changed;

/** Turns the open chat's translation on or off (the ⋮ menu's "Translate chat", the bar). */
export async function toggleChatTranslation(room: string) {
  await changeTranslation({ type: "room", room, on: !isRoomTranslated(room) });
  chat.wake();
}

/** Whether the bar shows: translated, sending translated, or offered (the chat is in another language). */
export function barShows(room: string | null): boolean {
  if (!room || !info()) return false;
  const offered = isOtherLanguage(state.chatLanguage, info()!.targetLanguage) && !info()!.offerDismissed.includes(room);
  return isRoomTranslated(room) || outgoingLanguage(room) !== null || offered;
}

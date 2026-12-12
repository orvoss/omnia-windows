// WhatsApp statuses as Stories (omnia-android's `OmniaWhatsAppStories`, `OmniaStoriesRow`, `OmniaStoryViewer`): circles
// above the WhatsApp view's pinned chats for the last day's statuses, and a viewer. The core reads the bridge's "WhatsApp
// Status Broadcast" room (core/src/omnia/whatsapp_stories.rs); which statuses were seen is kept on this computer.

import { createSignal } from "solid-js";
import { core, type MediaRef } from "./core";

export type StoryContent =
  | { type: "image"; media: MediaRef; filename: string }
  | { type: "video"; media: MediaRef; thumbnail: MediaRef | null; durationMs: number | null; filename: string }
  | { type: "text"; text: string };

export type ImageContent = Extract<StoryContent, { type: "image" }>;
export type VideoContent = Extract<StoryContent, { type: "video" }>;
export type TextContent = Extract<StoryContent, { type: "text" }>;

export type Story = { eventId: string; timestamp: number; content: StoryContent; caption: string | null };

/** One person's statuses, oldest first. `own` is the user's ("My status"). */
export type StoryPerson = { userId: string; name: string; avatar: string | null; own: boolean; stories: Story[] };

/** A person with which of their statuses were seen. */
export type ShownPerson = StoryPerson & { seen: boolean[]; allSeen: boolean };

/** How long a photo or text status shows; a video shows for its own length. */
export const STORY_SHOW_MS = 5000;
/** WhatsApp's green, for a status not seen yet. */
export const UNSEEN_COLOUR = "#25D366";
/** Seen ones are kept this long (a status lasts one day). */
const KEEP_MS = 2 * 24 * 60 * 60 * 1000;
const SEEN_KEY = "omnia.seenStories";

/** The people as shown: the user's own first, then the ones with something new, then seen ones ("Viewed updates"), the
 * newest first within each part. */
export function shownPeople(people: StoryPerson[], seen: ReadonlySet<string>): ShownPerson[] {
  const latest = (p: StoryPerson) => Math.max(...p.stories.map((s) => s.timestamp));
  return people
    .map((p) => {
      const flags = p.stories.map((s) => seen.has(s.eventId));
      return { ...p, seen: flags, allSeen: flags.every(Boolean) };
    })
    .sort((a, b) => Number(!a.own) - Number(!b.own) || Number(a.allSeen) - Number(b.allSeen) || latest(b) - latest(a));
}

/** Where the viewer starts in a person's statuses: the first not seen, else the first. */
export function firstUnseen(person: Pick<ShownPerson, "seen">): number {
  const at = person.seen.indexOf(false);
  return at >= 0 ? at : 0;
}

/** The ring round a person's picture as arcs (WhatsApp's: one per status, a small gap between them): each arc's start and
 * sweep in degrees, from the top. */
export function ringArcs(count: number, gap = 6): { start: number; sweep: number }[] {
  const n = Math.max(1, count);
  const space = n > 1 ? gap : 0;
  const sweep = 360 / n - space;
  return Array.from({ length: n }, (_, i) => ({ start: -90 + i * (sweep + space) + space / 2, sweep }));
}

/** What the viewer moves to from a status: the next one, the next person's, or closing. */
export type Step = { person: number; story: number } | "close";

export function nextStep(people: Pick<ShownPerson, "stories" | "seen">[], person: number, story: number): Step {
  if (story < people[person].stories.length - 1) return { person, story: story + 1 };
  if (person < people.length - 1) return { person: person + 1, story: firstUnseen(people[person + 1]) };
  return "close";
}

export function previousStep(people: Pick<ShownPerson, "stories" | "seen">[], person: number, story: number): Step {
  if (story > 0) return { person, story: story - 1 };
  if (person > 0) return { person: person - 1, story: firstUnseen(people[person - 1]) };
  return { person, story: 0 };
}

/** A picture or text status shows for [`STORY_SHOW_MS`], a video for its length (at least a second). */
export function showMs(content: StoryContent, videoLengthMs: number | null): number {
  if (content.type !== "video") return STORY_SHOW_MS;
  return Math.max(1000, videoLengthMs ?? content.durationMs ?? STORY_SHOW_MS);
}

/** Text statuses' backgrounds (WhatsApp's own come over without their colour), picked by the status. */
const TEXT_BACKGROUNDS = ["#075E54", "#128C7E", "#6A1B9A", "#AD1457", "#1565C0", "#EF6C00", "#2E7D32"];

export function textBackground(eventId: string): string {
  let h = 0;
  for (const c of eventId) h = (h * 31 + c.charCodeAt(0)) | 0;
  return TEXT_BACKGROUNDS[Math.abs(h) % TEXT_BACKGROUNDS.length];
}

/** Seen statuses (event id → when it was seen), minus those kept too long. */
export function readSeen(text: string | null, now = Date.now()): Map<string, number> {
  const seen = new Map<string, number>();
  try {
    const parsed = JSON.parse(text ?? "{}") as Record<string, unknown>;
    for (const [id, at] of Object.entries(parsed)) {
      if (typeof at === "number" && now - at < KEEP_MS) seen.set(id, at);
    }
  } catch {
    // Unreadable: nothing is seen.
  }
  return seen;
}

function load(): Map<string, number> {
  try {
    return readSeen(localStorage.getItem(SEEN_KEY));
  } catch {
    return new Map();
  }
}

const [seenIds, setSeenIds] = createSignal<ReadonlySet<string>>(new Set(load().keys()));
const [people, setPeople] = createSignal<StoryPerson[]>([]);
export { people as storyPeople };

/** The statuses seen so far. */
export { seenIds };

/** Marks a status seen (kept on this computer). */
export function markSeen(eventId: string) {
  if (seenIds().has(eventId)) return;
  const kept = load();
  kept.set(eventId, Date.now());
  setSeenIds(new Set(kept.keys()));
  try {
    localStorage.setItem(SEEN_KEY, JSON.stringify(Object.fromEntries(kept)));
  } catch {
    // Not kept past this run; it still counts now.
  }
}

/** Reads the statuses again; a failure leaves what was shown. */
export async function refreshStories() {
  try {
    setPeople(await core.whatsappStories());
  } catch (e) {
    console.warn("Couldn't read the WhatsApp statuses", e);
  }
}

export function clearStories() {
  setPeople([]);
}

/** Whether the list shows the Stories row: the WhatsApp view of the plain inbox. */
export function storiesShown(selection: { view: string; network: string | null }): boolean {
  return selection.network === "whatsapp" && selection.view === "inbox";
}

const [viewing, setViewing] = createSignal<number | null>(null);
export { viewing };
export const openStories = (personIndex: number) => setViewing(personIndex);
export const closeStories = () => setViewing(null);

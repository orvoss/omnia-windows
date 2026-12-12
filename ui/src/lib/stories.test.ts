import { describe, expect, it } from "vitest";
import { firstUnseen, nextStep, previousStep, readSeen, ringArcs, shownPeople, showMs, storiesShown, textBackground, type Story, type StoryPerson } from "./stories";

const story = (id: string, timestamp: number): Story => ({ eventId: id, timestamp, content: { type: "text", text: id }, caption: null });
const person = (id: string, stories: Story[], own = false): StoryPerson => ({ userId: id, name: id, avatar: null, own, stories });

describe("stories", () => {
  const alice = person("@alice", [story("$a1", 100), story("$a2", 300)]);
  const bob = person("@bob", [story("$b1", 200)]);
  const me = person("@me", [story("$m1", 50)], true);

  it("puts the user's own first, then unseen ones, then seen ones, the newest first", () => {
    expect(shownPeople([alice, bob, me], new Set()).map((p) => p.userId)).toEqual(["@me", "@alice", "@bob"]);
    expect(shownPeople([alice, bob, me], new Set(["$a1", "$a2"])).map((p) => p.userId)).toEqual(["@me", "@bob", "@alice"]);
    // Part seen still has something new.
    expect(shownPeople([alice, bob], new Set(["$a1"])).map((p) => p.userId)).toEqual(["@alice", "@bob"]);
  });

  it("knows which of a person's statuses were seen", () => {
    const [a] = shownPeople([alice], new Set(["$a1"]));
    expect(a.seen).toEqual([true, false]);
    expect(a.allSeen).toBe(false);
    expect(firstUnseen(a)).toBe(1);
    const [all] = shownPeople([alice], new Set(["$a1", "$a2"]));
    expect(all.allSeen).toBe(true);
    expect(firstUnseen(all)).toBe(0);
  });

  it("moves on through the statuses, then the next person, then closes", () => {
    const people = shownPeople([alice, bob], new Set(["$b1"]));
    expect(nextStep(people, 0, 0)).toEqual({ person: 0, story: 1 });
    expect(nextStep(people, 0, 1)).toEqual({ person: 1, story: 0 });
    expect(nextStep(people, 1, 0)).toBe("close");
  });

  it("goes back through the statuses, then the person before, and stays at the start", () => {
    const people = shownPeople([alice, bob], new Set());
    expect(previousStep(people, 0, 1)).toEqual({ person: 0, story: 0 });
    expect(previousStep(people, 1, 0)).toEqual({ person: 0, story: 0 });
    expect(previousStep(people, 0, 0)).toEqual({ person: 0, story: 0 });
  });

  it("draws one arc per status with gaps, a whole circle for one", () => {
    expect(ringArcs(1)).toEqual([{ start: -90, sweep: 360 }]);
    const three = ringArcs(3);
    expect(three).toHaveLength(3);
    expect(three[0].sweep).toBeCloseTo(114);
    expect(three[1].start - three[0].start).toBeCloseTo(120);
  });

  it("shows a picture or text for five seconds and a video for its length, at least a second", () => {
    const text = { type: "text", text: "hi" } as const;
    const media = { key: "s/v", encrypted: false, mime: null, size: null };
    const video = { type: "video", media, thumbnail: null, durationMs: 8000, filename: "v.mp4" } as const;
    expect(showMs(text, null)).toBe(5000);
    expect(showMs(video, 12000)).toBe(12000);
    expect(showMs(video, null)).toBe(8000);
    expect(showMs({ ...video, durationMs: 200 }, null)).toBe(1000);
  });

  it("is shown in the WhatsApp view of the plain inbox only", () => {
    expect(storiesShown({ view: "inbox", network: "whatsapp" })).toBe(true);
    expect(storiesShown({ view: "inbox", network: null })).toBe(false);
    expect(storiesShown({ view: "archive", network: "whatsapp" })).toBe(false);
  });

  it("remembers seen statuses for two days", () => {
    const now = 10 * 24 * 60 * 60 * 1000;
    const text = JSON.stringify({ $new: now - 1000, $old: now - 3 * 24 * 60 * 60 * 1000, $bad: "x" });
    expect([...readSeen(text, now).keys()]).toEqual(["$new"]);
    expect(readSeen("not json", now).size).toBe(0);
    expect(readSeen(null, now).size).toBe(0);
  });

  it("gives a text status one of the backgrounds, steadily", () => {
    expect(textBackground("$a")).toBe(textBackground("$a"));
    expect(textBackground("$a")).toMatch(/^#[0-9A-F]{6}$/);
  });
});

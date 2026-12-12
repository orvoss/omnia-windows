import { describe, expect, it } from "vitest";
import type { EventEntry, TimelineEntry } from "./core";
import { isOtherLanguage, nextBatch, othersTexts, translatableText } from "./translation";

const event = (id: string, own: boolean, content: EventEntry["content"], deleted = false) =>
  ({ kind: "event", id, own, content, deleted }) as unknown as TimelineEntry;
const text = (body: string) => ({ type: "text", body, html: null }) as const;

describe("translation", () => {
  it("covers text messages and captions, not other kinds", () => {
    expect(translatableText(text("Hola"))).toBe("Hola");
    expect(translatableText(text("  "))).toBeNull();
    expect(translatableText({ type: "image", caption: "En la playa" } as EventEntry["content"])).toBe("En la playa");
    expect(translatableText({ type: "image", caption: null } as EventEntry["content"])).toBeNull();
    expect(translatableText({ type: "location", body: "Madrid", geoUri: "geo:0,0" })).toBeNull();
  });

  it("translates other people's messages, newest first, each once", () => {
    const entries: TimelineEntry[] = [
      { kind: "dayDivider", id: "d", timestamp: 0 },
      event("1", false, text("Hola")),
      event("2", true, text("Hi")),
      event("3", false, text("¿Qué tal?")),
      event("4", false, text("Hola")),
      event("5", false, text("Borrado"), true),
    ];
    expect(othersTexts(entries)).toEqual(["Hola", "¿Qué tal?"]);
  });

  it("asks for what's on screen first, then the newest, never twice", () => {
    const wanted = ["a", "b", "c", "d", "e"];
    expect(nextBatch(wanted, new Set(), new Map(), new Set(["d"]), 3)).toEqual(["d", "a", "b"]);
    expect(nextBatch(wanted, new Set(["a", "d"]), new Map([["b", true]]), new Set(), 3)).toEqual(["c", "e"]);
    expect(nextBatch(wanted, new Set(wanted), new Map(), new Set(), 3)).toEqual([]);
  });

  it("offers a chat only in another language", () => {
    expect(isOtherLanguage("es", "en")).toBe(true);
    expect(isOtherLanguage("en", "en-AU")).toBe(false);
    expect(isOtherLanguage(null, "en")).toBe(false);
  });
});

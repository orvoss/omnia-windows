import { describe, expect, it } from "vitest";
import { editableField, isPasteKey, pasteIsEmpty, utf8ReadAsLatin1 } from "./plainPaste";

const data = (text: string, types: string[] = [], files = 0) => ({ getData: () => text, types, files: { length: files } });

describe("plainPaste", () => {
  it("only steps in when the paste brought nothing", () => {
    expect(pasteIsEmpty(null)).toBe(true);
    expect(pasteIsEmpty(data("", ["text/plain"]))).toBe(true);
    expect(pasteIsEmpty(data("😀", ["text/plain"]))).toBe(false);
    expect(pasteIsEmpty(data("", ["text/html"]))).toBe(false);
    expect(pasteIsEmpty(data("", ["Files"], 1))).toBe(false);
  });

  it("decodes UTF-8 that GTK read as Latin-1", () => {
    const mangle = (s: string) => String.fromCharCode(...new TextEncoder().encode(s));
    expect(utf8ReadAsLatin1(mangle("😀"))).toBe("😀");
    expect(utf8ReadAsLatin1(mangle("hi 👋🏽 there"))).toBe("hi 👋🏽 there");
    expect(utf8ReadAsLatin1("café")).toBeNull();
    expect(utf8ReadAsLatin1("plain")).toBeNull();
    expect(utf8ReadAsLatin1("😀")).toBeNull();
  });

  it("knows text fields", () => {
    const area = document.createElement("textarea");
    expect(editableField(area)).toBe(area);
    area.readOnly = true;
    expect(editableField(area)).toBeNull();
    const search = document.createElement("input");
    search.type = "search";
    expect(editableField(search)).toBe(search);
    const box = document.createElement("input");
    box.type = "checkbox";
    expect(editableField(box)).toBeNull();
    expect(editableField(document.createElement("div"))).toBeNull();
  });

  it("knows paste keys by their key, not their code", () => {
    const k = (key: string, mods: Partial<Record<"shiftKey" | "ctrlKey" | "altKey" | "metaKey", boolean>> = {}) =>
      ({ key, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, ...mods });
    expect(isPasteKey(k("Insert", { shiftKey: true }))).toBe(true);
    expect(isPasteKey(k("v", { ctrlKey: true }))).toBe(true);
    expect(isPasteKey(k("V", { ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isPasteKey(k("Insert"))).toBe(false);
    expect(isPasteKey(k("Insert", { ctrlKey: true }))).toBe(false);
    expect(isPasteKey(k("v"))).toBe(false);
    expect(isPasteKey(k("v", { ctrlKey: true, altKey: true }))).toBe(false);
  });
});

import { describe, expect, it } from "vitest";
import { leftoverLabel, linkedTranslation, linksIn } from "./translatedLinks";

describe("links in a translated message", () => {
  it("reads the links of a formatted message, else of its plain text, once each", () => {
    const html = 'Read <a href="https://a.example/x">the article</a> and <a href="https://a.example/x">again</a>';
    expect(linksIn(html, "ignored")).toEqual([{ url: "https://a.example/x", text: "the article" }]);
    expect(linksIn(null, "see https://b.example/y.")).toEqual([{ url: "https://b.example/y", text: "https://b.example/y" }]);
    expect(linksIn(null, "no links here")).toEqual([]);
  });

  it("links the URLs the translation contains", () => {
    const { parts, leftover } = linkedTranslation("Look at https://b.example/y now", [{ url: "https://b.example/y", text: "https://b.example/y" }]);
    expect(parts).toEqual([{ text: "Look at " }, { text: "https://b.example/y", url: "https://b.example/y" }, { text: " now" }]);
    expect(leftover).toEqual([]);
  });

  it("links an original link whose label survived the translation", () => {
    const { parts, leftover } = linkedTranslation("Read the Article today", [{ url: "https://a.example/x", text: "the article" }]);
    expect(parts).toEqual([{ text: "Read " }, { text: "the Article", url: "https://a.example/x" }, { text: " today" }]);
    expect(leftover).toEqual([]);
  });

  it("lists a hidden link whose label was translated under the translation", () => {
    const link = { url: "https://a.example/x", text: "el artículo" };
    const { parts, leftover } = linkedTranslation("Read the article", [link]);
    expect(parts).toEqual([{ text: "Read the article" }]);
    expect(leftover).toEqual([link]);
    expect(leftoverLabel(link)).toBe("el artículo");
    expect(leftoverLabel({ url: "https://a.example/x", text: "https://a.example/x" })).toBe("https://a.example/x");
    expect(leftoverLabel({ url: "https://a.example/x", text: " " })).toBe("https://a.example/x");
  });

  it("doesn't place a label over a link already in the text, nor a one-letter label", () => {
    const { parts, leftover } = linkedTranslation("go to https://a.example/x or here", [
      { url: "https://a.example/x", text: "here" },
      { url: "https://c.example", text: "o" },
    ]);
    expect(parts.filter((p) => p.url)).toEqual([{ text: "https://a.example/x", url: "https://a.example/x" }]);
    expect(leftover).toEqual([{ url: "https://c.example", text: "o" }]);
  });
});

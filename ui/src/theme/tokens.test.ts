// @ts-expect-error The UI has no Node types, and Vitest makes `tokens.css?raw` empty.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import shared from "./omnia-tokens.json";

const css: string = readFileSync("src/theme/tokens.css", "utf8");

/** The custom properties set in the block that starts with `selector`. */
function tokens(selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`);
  expect(start).toBeGreaterThan(-1);
  const block = css.slice(start, css.indexOf("\n}", start));
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2]]));
}

// omnia-tokens.json is the same file as omnia-android's libraries/omnia/src/test/resources/omnia-tokens.json, whose
// OmniaTokensTest checks the phone's colours against it. Change a colour in both apps and both copies.
describe("omnia's default colours are the phone's", () => {
  it("in dark mode", () => expect(tokens(":root")).toMatchObject(shared.dark));
  it("in light mode", () => expect(tokens(':root[data-theme="light"]')).toMatchObject(shared.light));
});

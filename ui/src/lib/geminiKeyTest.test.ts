import { describe, expect, it } from "vitest";
import { geminiCheckMessage } from "./translation";

describe("the Gemini key test", () => {
  it("says what Google said", () => {
    expect(geminiCheckMessage({ kind: "works", translation: "Hello" })).toEqual({ text: "✓ The key works. Gemini answered: Hello", good: true, detail: null });
    const invalid = geminiCheckMessage({ kind: "failed", problem: "invalid", detail: "API key not valid." });
    expect(invalid.good).toBe(false);
    expect(invalid.text).toContain("isn't valid");
    expect(invalid.detail).toBe("API key not valid.");
  });

  it("counts a used-up free limit as a valid key, and says nothing more without a message", () => {
    expect(geminiCheckMessage({ kind: "failed", problem: "limitReached", detail: "HTTP 429" }).good).toBe(true);
    expect(geminiCheckMessage({ kind: "failed", problem: "noKey", detail: null }).detail).toBeNull();
  });
});

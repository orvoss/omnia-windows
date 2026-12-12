import { expect, it } from "vitest";
import { lengthWarning, textLength } from "./textLength";

it("counts characters, not UTF-16 units, of the trimmed text", () => {
  expect(textLength("  a😀b ")).toBe(3);
});

it("warns only past the limit, with the network's name", () => {
  expect(lengthWarning("abcde", 5, "WhatsApp")).toBeNull();
  expect(lengthWarning("abcdef", 5, "WhatsApp")).toBe("1 character over the limit for WhatsApp");
  expect(lengthWarning("a".repeat(1005), 5, "Signal")).toBe("1,000 characters over the limit for Signal");
  expect(lengthWarning("abcdef", 5, null)).toBe("1 character over the limit for this network");
  expect(lengthWarning("abcdef", null, "Signal")).toBeNull();
});

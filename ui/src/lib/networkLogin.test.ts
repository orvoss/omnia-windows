import { describe, expect, it } from "vitest";
import { fieldProblem } from "../components/NetworkLogin";
import { webFor, type InputField } from "./networkLogin";

const field = (over: Partial<InputField>): InputField => ({
  type: "other",
  id: "f",
  name: "F",
  description: "",
  defaultValue: "",
  optional: false,
  pattern: null,
  options: [],
  ...over,
});

describe("login fields", () => {
  it("needs a value unless optional", () => {
    expect(fieldProblem(field({}), "  ")).toBe("Required");
    expect(fieldProblem(field({ optional: true }), "")).toBeNull();
  });

  it("checks the bridge's pattern", () => {
    const phone = field({ type: "phoneNumber", pattern: "^\\+\\d+$" });
    expect(fieldProblem(phone, "0412")).toBe("That doesn't look right");
    expect(fieldProblem(phone, "+61412")).toBeNull();
  });

  it("leaves a pattern JavaScript can't read to the bridge", () => {
    expect(fieldProblem(field({ pattern: "(?P<x>a)" }), "b")).toBeNull();
  });
});

describe("website sign-ins", () => {
  const step = (stepId: string) => ({ type: "cookies" as const, loginId: "l", stepId, instructions: "", url: "https://x.com", hidden: false });
  const cookies = (stepId: string, over: Partial<{ submitting: boolean; error: string | null; viaServer: boolean; viewUrl: string | null }> = {}) =>
    ({ kind: "cookies", step: step(stepId), submitting: false, error: null, viaServer: false, viewUrl: null, ...over }) as const;

  it("opens a window for each new cookies step", () => {
    expect(webFor(cookies("a"), { kind: "loading" })).toBe("cookies");
    expect(webFor(cookies("b"), cookies("a"))).toBe("cookies");
  });

  it("doesn't open it again for the same step, while sending, or after a refusal", () => {
    expect(webFor(cookies("a"), cookies("a"))).toBeNull();
    expect(webFor(cookies("a", { submitting: true }), { kind: "loading" })).toBeNull();
    expect(webFor(cookies("a", { error: "No" }), cookies("a", { submitting: true }))).toBeNull();
  });

  it("shows the server's login browser once its page is known, and not again for it", () => {
    const loading = cookies("a", { viaServer: true });
    expect(webFor(loading, { kind: "loading" })).toBeNull();
    const open = cookies("a", { viaServer: true, viewUrl: "https://h/view/s1/" });
    expect(webFor(open, loading)).toBe("browser");
    expect(webFor(open, open)).toBeNull();
    expect(webFor({ ...open, submitting: true }, open)).toBeNull();
  });

  it("opens Discord's website once", () => {
    expect(webFor({ kind: "discordWeb", submitting: false }, { kind: "discordChoice" })).toBe("discord");
    expect(webFor({ kind: "discordWeb", submitting: false }, { kind: "discordWeb", submitting: false })).toBeNull();
    expect(webFor({ kind: "complete", instructions: "" }, null)).toBeNull();
  });
});

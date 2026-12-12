import { describe, expect, it } from "vitest";
import { applyEdit, formatEdit, quoted, type Format } from "./markdown";

/** Applies `format` to the selection marked by [ ] in `input`; shows the result with the new selection in [ ]. */
function run(input: string, format: Format): string {
  const start = input.indexOf("[");
  const end = input.indexOf("]") - 1;
  const text = input.replace("[", "").replace("]", "");
  const edit = formatEdit(text, start, end, format);
  const out = applyEdit(text, edit);
  return out.slice(0, edit.selStart) + "[" + out.slice(edit.selStart, edit.selEnd) + "]" + out.slice(edit.selEnd);
}

describe("inline formats", () => {
  it("wrap the selection", () => {
    expect(run("a [word] b", "bold")).toBe("a **[word]** b");
    expect(run("a [word] b", "italic")).toBe("a *[word]* b");
    expect(run("a [word] b", "strike")).toBe("a ~~[word]~~ b");
    expect(run("a [word] b", "code")).toBe("a `[word]` b");
  });
  it("put the cursor between markers when nothing is selected", () => {
    expect(run("a [] b", "bold")).toBe("a **[]** b");
  });
  it("toggle off when already wrapped", () => {
    expect(run("a **[word]** b", "bold")).toBe("a [word] b");
    expect(run("a [**word**] b", "bold")).toBe("a [word] b");
  });
  it("keep spaces outside the markers", () => {
    expect(run("a[ word ]b", "bold")).toBe("a **[word]** b");
  });
  it("make a fenced block of several lines of code", () => {
    expect(run("[one\ntwo]", "code")).toBe("```\n[one\ntwo]\n```");
  });
});

describe("links", () => {
  it("leave the address to type after the selected text", () => {
    expect(run("see [this] now", "link")).toBe("see [this]([https://]) now");
  });
  it("select the placeholder text when nothing is selected", () => {
    expect(run("[]", "link")).toBe("[[text]](https://)");
  });
  it("use a selected address as the target", () => {
    expect(run("[https://x.org]", "link")).toBe("[[]](https://x.org)");
  });
});

describe("line formats", () => {
  it("quote every line touched and toggle off", () => {
    expect(run("a\n[b\nc]\nd", "quote")).toBe("a\n[> b\n> c]\nd");
    expect(run("[> b\n> c]", "quote")).toBe("[b\nc]");
  });
  it("make lists", () => {
    expect(run("[a\nb]", "bullets")).toBe("[- a\n- b]");
    expect(run("[a\nb]", "numbers")).toBe("[1. a\n2. b]");
    expect(run("x[]y", "bullets")).toBe("[- xy]");
  });
});

it("quoted turns text into a Markdown quote with room to answer", () => {
  expect(quoted("one\n\ntwo\n")).toBe("> one\n>\n> two\n\n");
});

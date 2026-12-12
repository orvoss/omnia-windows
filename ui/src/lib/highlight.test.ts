import { describe, expect, it } from "vitest";
import draculaJson from "./testdata/dracula.json?raw";
import { highlight, highlightBlocks, languageOf } from "./highlight";
import { DRACULA_PYCHARM, parseTheme, syncedForm } from "./vscode-theme";

const dracula = parseTheme(draculaJson)!;

/** The colour of the span holding exactly `part`. */
function colourOf(html: string, part: string): string | null {
  const div = document.createElement("div");
  div.innerHTML = html;
  const span = [...div.querySelectorAll("span")].find((s) => s.textContent === part);
  return span ? span.style.color : null;
}

const rgb = (hex: string) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgb(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255})`;
};

describe("code highlighting", () => {
  it("knows languages by their usual names", () => {
    expect(languageOf("py")).toBe("python");
    expect(languageOf("Rust")).toBe("rust");
    expect(languageOf("sh")).toBe("shellscript");
    expect(languageOf("brainfuck")).toBeNull();
    expect(languageOf(null)).toBeNull();
  });

  it("colours code with an imported theme's own rules", async () => {
    const html = (await highlight('def f(x):\n    return "hi"  # note', "python", dracula))!;
    expect(colourOf(html, "def")).toBe(rgb("#FF79C6"));
    expect(colourOf(html, "f")).toBe(rgb("#50FA7B"));
    expect(colourOf(html, "# note")).toBe(rgb("#6272A4"));
    expect(html).toContain("\n");
  });

  it("colours code with a synced theme's resolved tokens", async () => {
    const html = (await highlight('let x = "hi"; // note', "rust", syncedForm(DRACULA_PYCHARM)))!;
    expect(colourOf(html, "let")).toBe(rgb("#FF79C6"));
    expect(colourOf(html, "// note")).toBe(rgb("#97A3CB"));
  });

  it("leaves unknown languages alone", async () => {
    expect(await highlight("x", "brainfuck", dracula)).toBeNull();
  });

  it("highlights code blocks in place and puts them back without a theme", async () => {
    const root = document.createElement("span");
    root.innerHTML = '<pre><code class="language-js">const a = 1 &lt; 2;</code></pre>';
    document.body.append(root);
    await highlightBlocks(root, dracula);
    const code = root.querySelector("code")!;
    expect(code.className).toBe("language-js");
    expect(code.querySelectorAll("span").length).toBeGreaterThan(1);
    expect(code.textContent).toBe("const a = 1 < 2;");
    await highlightBlocks(root, null);
    expect(code.querySelector("span")).toBeNull();
    expect(code.textContent).toBe("const a = 1 < 2;");
    root.remove();
  });
});

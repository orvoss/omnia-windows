// Code blocks highlighted with the selected VS Code theme, like omnia-android's `OmniaCodeHighlight` (which has a small
// highlighter of its own; Shiki here reads TextMate grammars and the theme's own rules). Only with a theme selected;
// without one, code blocks stay one colour. The grammars are loaded the first time a language is shown.

import type { HighlighterCore, LanguageRegistration, ThemedToken } from "shiki/core";
import { shikiTheme, type LibraryTheme } from "./vscode-theme";

type Grammar = () => Promise<{ default: LanguageRegistration[] }>;

/** The languages highlighted (common ones; others stay plain), by their names in `language-…` classes. */
const GRAMMARS: Record<string, Grammar> = {
  bash: () => import("@shikijs/langs/bash"),
  bat: () => import("@shikijs/langs/bat"),
  c: () => import("@shikijs/langs/c"),
  clojure: () => import("@shikijs/langs/clojure"),
  cmake: () => import("@shikijs/langs/cmake"),
  cpp: () => import("@shikijs/langs/cpp"),
  csharp: () => import("@shikijs/langs/csharp"),
  css: () => import("@shikijs/langs/css"),
  dart: () => import("@shikijs/langs/dart"),
  diff: () => import("@shikijs/langs/diff"),
  dockerfile: () => import("@shikijs/langs/dockerfile"),
  elixir: () => import("@shikijs/langs/elixir"),
  fish: () => import("@shikijs/langs/fish"),
  go: () => import("@shikijs/langs/go"),
  graphql: () => import("@shikijs/langs/graphql"),
  groovy: () => import("@shikijs/langs/groovy"),
  haskell: () => import("@shikijs/langs/haskell"),
  hcl: () => import("@shikijs/langs/hcl"),
  html: () => import("@shikijs/langs/html"),
  ini: () => import("@shikijs/langs/ini"),
  java: () => import("@shikijs/langs/java"),
  javascript: () => import("@shikijs/langs/javascript"),
  json: () => import("@shikijs/langs/json"),
  jsonc: () => import("@shikijs/langs/jsonc"),
  jsx: () => import("@shikijs/langs/jsx"),
  kotlin: () => import("@shikijs/langs/kotlin"),
  latex: () => import("@shikijs/langs/latex"),
  lua: () => import("@shikijs/langs/lua"),
  makefile: () => import("@shikijs/langs/makefile"),
  markdown: () => import("@shikijs/langs/markdown"),
  nginx: () => import("@shikijs/langs/nginx"),
  nix: () => import("@shikijs/langs/nix"),
  "objective-c": () => import("@shikijs/langs/objective-c"),
  perl: () => import("@shikijs/langs/perl"),
  php: () => import("@shikijs/langs/php"),
  powershell: () => import("@shikijs/langs/powershell"),
  proto: () => import("@shikijs/langs/proto"),
  python: () => import("@shikijs/langs/python"),
  r: () => import("@shikijs/langs/r"),
  regexp: () => import("@shikijs/langs/regexp"),
  ruby: () => import("@shikijs/langs/ruby"),
  rust: () => import("@shikijs/langs/rust"),
  scala: () => import("@shikijs/langs/scala"),
  scss: () => import("@shikijs/langs/scss"),
  shellscript: () => import("@shikijs/langs/shellscript"),
  sql: () => import("@shikijs/langs/sql"),
  svelte: () => import("@shikijs/langs/svelte"),
  swift: () => import("@shikijs/langs/swift"),
  toml: () => import("@shikijs/langs/toml"),
  tsx: () => import("@shikijs/langs/tsx"),
  typescript: () => import("@shikijs/langs/typescript"),
  vue: () => import("@shikijs/langs/vue"),
  xml: () => import("@shikijs/langs/xml"),
  yaml: () => import("@shikijs/langs/yaml"),
  zig: () => import("@shikijs/langs/zig"),
  zsh: () => import("@shikijs/langs/zsh"),
};

const ALIASES: Record<string, string> = {
  py: "python", python3: "python", js: "javascript", mjs: "javascript", cjs: "javascript", node: "javascript",
  ts: "typescript", mts: "typescript", sh: "shellscript", shell: "shellscript", console: "shellscript",
  ps1: "powershell", pwsh: "powershell", rs: "rust", kt: "kotlin", kts: "kotlin", cs: "csharp", "c#": "csharp",
  "c++": "cpp", cc: "cpp", h: "c", hpp: "cpp", golang: "go", rb: "ruby", yml: "yaml", md: "markdown", docker: "dockerfile",
  htm: "html", xhtml: "html", svg: "xml", objc: "objective-c", tex: "latex", make: "makefile", cmd: "bat", batch: "bat",
  patch: "diff", gql: "graphql", tf: "hcl", terraform: "hcl", protobuf: "proto", ex: "elixir", exs: "elixir", hs: "haskell",
  clj: "clojure", pl: "perl", cfg: "ini", conf: "ini", regex: "regexp", json5: "jsonc",
};

/** The grammar name for a `language-…` class's language, or `null` if it isn't highlighted. */
export function languageOf(name: string | null | undefined): string | null {
  if (!name) return null;
  const lower = name.toLowerCase();
  const id = ALIASES[lower] ?? lower;
  return id in GRAMMARS ? id : null;
}

let highlighter: Promise<HighlighterCore> | null = null;
const loading = new Map<string, Promise<void>>();
const themeIds = new Map<string, string>();

/** Shiki itself is loaded the first time it's needed, not with the window. */
function getHighlighter() {
  highlighter ??= Promise.all([import("shiki/core"), import("shiki/engine/javascript")]).then(([{ createHighlighterCore }, { createJavaScriptRegexEngine }]) =>
    createHighlighterCore({ themes: [], langs: [], engine: createJavaScriptRegexEngine({ forgiving: true }) }),
  );
  return highlighter;
}

async function loadLanguage(h: HighlighterCore, id: string) {
  let pending = loading.get(id);
  if (!pending) {
    pending = GRAMMARS[id]().then((m) => h.loadLanguage(...m.default));
    loading.set(id, pending);
  }
  await pending;
}

/** The highlighter's name for `theme`, loading it the first time (a changed theme is a new one). */
async function loadTheme(h: HighlighterCore, theme: LibraryTheme): Promise<string> {
  const key = JSON.stringify(theme);
  let id = themeIds.get(key);
  if (!id) {
    id = `omnia-${themeIds.size}`;
    await h.loadTheme(shikiTheme(theme, id) as never);
    themeIds.set(key, id);
  }
  return id;
}

const passes = new WeakMap<HTMLElement, number>();

const escapeHtml = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Shiki's tokens as spans (only the colour and style; the background is the code block's). */
export function tokensToHtml(lines: ThemedToken[][]): string {
  return lines
    .map((line) =>
      line
        .map((token) => {
          const style: string[] = [];
          if (token.color) style.push(`color:${token.color}`);
          const font = token.fontStyle ?? 0;
          if (font > 0) {
            if (font & 1) style.push("font-style:italic");
            if (font & 2) style.push("font-weight:bold");
            if (font & 4) style.push("text-decoration:underline");
          }
          return style.length ? `<span style="${style.join(";")}">${escapeHtml(token.content)}</span>` : escapeHtml(token.content);
        })
        .join(""),
    )
    .join("\n");
}

/** `code` highlighted as `language` with `theme`, as HTML; `null` if its language isn't highlighted. */
export async function highlight(code: string, language: string | null, theme: LibraryTheme): Promise<string | null> {
  const id = languageOf(language);
  if (!id) return null;
  const h = await getHighlighter();
  await loadLanguage(h, id);
  const themeId = await loadTheme(h, theme);
  return tokensToHtml(h.codeToTokensBase(code, { lang: id, theme: themeId }));
}

/**
 * Highlights the code blocks (`<pre><code class="language-…">`) in `root` with `theme`, or puts them back to plain text
 * without one. The code element and its class stay; only what's inside changes.
 */
export async function highlightBlocks(root: HTMLElement, theme: LibraryTheme | null) {
  // Only the latest pass over `root` changes it (an older one may finish later).
  const pass = (passes.get(root) ?? 0) + 1;
  passes.set(root, pass);
  for (const code of root.querySelectorAll<HTMLElement>("pre > code")) {
    const text = code.textContent ?? "";
    if (!theme) {
      if (code.dataset.highlighted) {
        code.textContent = text;
        delete code.dataset.highlighted;
      }
      continue;
    }
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice("language-".length) ?? null;
    try {
      const html = await highlight(text, language, theme);
      // The block may have been redrawn (or the theme changed) meanwhile.
      if (html === null || passes.get(root) !== pass || !code.isConnected || code.textContent !== text) continue;
      code.innerHTML = html;
      code.dataset.highlighted = "1";
    } catch (e) {
      console.warn("Couldn't highlight a code block", e);
    }
  }
}

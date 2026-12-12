// The composer's formatting buttons and shortcuts: they wrap the selection in Markdown (the core sends the text as
// Markdown). Each returns an edit to apply to the text, so the composer can make it through the browser's undo.

export type Format = "bold" | "italic" | "strike" | "code" | "link" | "quote" | "bullets" | "numbers";

/** Replace `from` to `to` with `insert`, then select `selStart` to `selEnd` (positions in the new text). */
export type Edit = { from: number; to: number; insert: string; selStart: number; selEnd: number };

const MARKERS: Partial<Record<Format, string>> = { bold: "**", italic: "*", strike: "~~", code: "`" };

/** The text after `edit`. */
export function applyEdit(text: string, edit: Edit): string {
  return text.slice(0, edit.from) + edit.insert + text.slice(edit.to);
}

/** The edit for `format` on the selection `start` to `end`. */
export function formatEdit(text: string, start: number, end: number, format: Format): Edit {
  const marker = MARKERS[format];
  if (marker) return inline(text, start, end, marker, format === "code");
  if (format === "link") return link(text, start, end);
  return lines(text, start, end, format);
}

function inline(text: string, start: number, end: number, marker: string, isCode: boolean): Edit {
  const n = marker.length;
  // Already wrapped, with the markers just outside the selection: take them off.
  if (start >= n && text.slice(start - n, start) === marker && text.slice(end, end + n) === marker && end > start) {
    return { from: start - n, to: end + n, insert: text.slice(start, end), selStart: start - n, selEnd: end - n };
  }
  // Or inside it.
  const selected = text.slice(start, end);
  if (selected.length > 2 * n && selected.startsWith(marker) && selected.endsWith(marker)) {
    const inner = selected.slice(n, -n);
    return { from: start, to: end, insert: inner, selStart: start, selEnd: start + inner.length };
  }
  // Several lines of code are a fenced block.
  if (isCode && selected.includes("\n")) {
    const insert = `\`\`\`\n${selected.replace(/\n$/, "")}\n\`\`\``;
    return { from: start, to: end, insert, selStart: start + 4, selEnd: start + 4 + selected.replace(/\n$/, "").length };
  }
  // Spaces stay outside the markers: "** a **" isn't bold.
  const lead = selected.length - selected.trimStart().length;
  const trail = selected.length - selected.trimEnd().length;
  const core = selected.trim();
  if (!core) {
    return { from: start, to: end, insert: marker + marker, selStart: start + n, selEnd: start + n };
  }
  const insert = selected.slice(0, lead) + marker + core + marker + selected.slice(selected.length - trail);
  return { from: start, to: end, insert, selStart: start + lead + n, selEnd: start + lead + n + core.length };
}

function link(text: string, start: number, end: number): Edit {
  const selected = text.slice(start, end);
  const url = "https://";
  if (/^(https?:\/\/|www\.)\S+$/i.test(selected)) {
    // A link pasted or selected becomes the target; the user types its text.
    return { from: start, to: end, insert: `[](${selected})`, selStart: start + 1, selEnd: start + 1 };
  }
  const label = selected || "text";
  const insert = `[${label}](${url})`;
  // The address is what's left to type; with nothing selected the label is too.
  return selected
    ? { from: start, to: end, insert, selStart: start + label.length + 3, selEnd: start + label.length + 3 + url.length }
    : { from: start, to: end, insert, selStart: start + 1, selEnd: start + 1 + label.length };
}

function lines(text: string, start: number, end: number, format: Format): Edit {
  const from = text.lastIndexOf("\n", start - 1) + 1;
  // A selection ending right after a line break doesn't take the next line.
  const last = end > start && text[end - 1] === "\n" ? end - 1 : end;
  const nl = text.indexOf("\n", last);
  const to = nl < 0 ? text.length : nl;
  const rows = text.slice(from, to).split("\n");
  const prefix = (i: number) => (format === "quote" ? "> " : format === "bullets" ? "- " : `${i + 1}. `);
  const existing = format === "quote" ? /^> ?/ : format === "bullets" ? /^[-*+] / : /^\d+\. /;
  const all = rows.every((r) => existing.test(r) || r === "");
  const out = rows.map((r, i) => (all ? r.replace(existing, "") : r === "" && rows.length > 1 ? r : prefix(i) + r));
  const insert = out.join("\n");
  const selStart = from;
  return { from, to, insert, selStart, selEnd: from + insert.length };
}

/** `text` as a Markdown quote, ready to put into the composer with a blank line after it for the reply. */
export function quoted(text: string): string {
  return text
    .replace(/\s+$/, "")
    .split("\n")
    .map((l) => (l ? `> ${l}` : ">"))
    .join("\n") + "\n\n";
}

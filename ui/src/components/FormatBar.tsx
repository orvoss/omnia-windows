import { For } from "solid-js";
import type { Format } from "../lib/markdown";
import { formatShortcut } from "../lib/platform";
import "./FormatBar.css";

/** The formatting buttons: each wraps the composer's selection in Markdown (lib/markdown.ts). */
const BUTTONS: { format: Format; label: string; title: string; class?: string }[] = [
  { format: "bold", label: "B", title: `Bold (${formatShortcut("Ctrl+B")})`, class: "bold" },
  { format: "italic", label: "I", title: `Italic (${formatShortcut("Ctrl+I")})`, class: "italic" },
  { format: "strike", label: "S", title: `Strikethrough (${formatShortcut("Ctrl+Shift+X")})`, class: "strike" },
  { format: "code", label: "<>", title: `Code (${formatShortcut("Ctrl+E")})`, class: "code" },
  { format: "link", label: "Link", title: `Link (${formatShortcut("Ctrl+Shift+K")})`, class: "link" },
  { format: "quote", label: "”", title: "Quote" },
  { format: "bullets", label: "•", title: "Bulleted list" },
  { format: "numbers", label: "1.", title: "Numbered list" },
];

export function FormatBar(props: { onFormat: (format: Format) => void }) {
  return (
    <div class="format-bar" role="toolbar" aria-label="Formatting">
      <For each={BUTTONS}>
        {(b) => (
          <button
            type="button"
            class={`format-button ${b.class ?? ""}`}
            title={b.title}
            aria-label={b.title}
            // Keep the selection in the text box.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => props.onFormat(b.format)}
          >
            {b.label}
          </button>
        )}
      </For>
    </div>
  );
}

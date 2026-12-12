// Pasting text that WebKitGTK gets wrong. A clipboard that only offers `text/plain` (Omarchy's emoji picker copies
// the emoji that way, then presses Shift+Insert) isn't read as UTF-8 by GTK 3: its last try, `STRING`, takes the
// bytes as Latin-1, so 😀 arrives as "ð\x9f\x98\x80", or nothing comes at all. A paste like that is put right here:
// mangled text is decoded again, and for an empty one the core reads `text/plain` itself (commands.rs
// `clipboard_text`). Either way the text is typed in.
//
// That picker's Shift+Insert often brings no paste at all: wtype sends it with a keymap holding only that key, and
// GTK 3 can't look the key up in it, so WebKit never treats it as a paste (the page still gets the keydown, as
// "Insert", though `code` may say something else). So when a paste key comes in and no paste follows, the core
// reads the clipboard the same way. The picker keeps the emoji there for 0.2 s after the key.

import { core } from "./core";

/** Whether a paste found nothing the web view can use: no text, no HTML, no files. */
export function pasteIsEmpty(data: Pick<DataTransfer, "getData" | "types"> & { files?: { length: number } } | null): boolean {
  if (!data) return true;
  if ((data.files?.length ?? 0) > 0) return false;
  if (data.getData("text/plain") !== "") return false;
  return !Array.from(data.types ?? []).some((t) => t === "text/html" || t === "text/uri-list" || t === "Files");
}

/**
 * `text` decoded again if it's UTF-8 that was read as Latin-1 (every character a byte, and the bytes valid UTF-8
 * with at least one character past ASCII), else null. Real Latin-1 text like "café" isn't valid UTF-8, so stays.
 */
export function utf8ReadAsLatin1(text: string): string | null {
  if (!/[\u0080-\u00ff]/.test(text) || /[^\u0000-\u00ff]/.test(text)) return null;
  const bytes = Uint8Array.from(text, (c) => c.charCodeAt(0));
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return null;
  }
}

/** A text field text can be typed into. */
export function editableField(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof HTMLElement)) return null;
  if (target instanceof HTMLTextAreaElement) return target.readOnly || target.disabled ? null : target;
  if (target instanceof HTMLInputElement) {
    const textual = ["text", "search", "url", "email", "tel", ""].includes(target.type);
    return textual && !target.readOnly && !target.disabled ? target : null;
  }
  return target.isContentEditable ? target : null;
}

/** Whether a keydown is a paste shortcut: Shift+Insert or Ctrl+V (Ctrl+Shift+V too). By `key`, not `code`. */
export function isPasteKey(e: Pick<KeyboardEvent, "key" | "shiftKey" | "ctrlKey" | "altKey" | "metaKey">): boolean {
  if (e.altKey || e.metaKey) return false;
  if (e.key === "Insert") return e.shiftKey && !e.ctrlKey;
  return e.ctrlKey && (e.key === "v" || e.key === "V");
}

/** How long a paste key waits for its paste before the core reads the clipboard itself. */
const PASTE_WAIT_MS = 60;

/** Types in the clipboard's `text/plain`, read by the core. */
function pasteFromCore(field: HTMLElement): void {
  core.clipboardText().then(
    (text) => {
      if (!text) return;
      field.focus();
      // Typed in as if pasted: the field's input handlers run, and Ctrl+Z undoes it.
      document.execCommand("insertText", false, text);
    },
    () => {},
  );
}

/** Installs the fallback (Linux only: WebView2 pastes `text/plain` itself). */
export function installPlainPaste(): void {
  if (!/Linux/i.test(navigator.userAgent) || /Android/i.test(navigator.userAgent)) return;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  document.addEventListener(
    "keydown",
    (e) => {
      if (e.repeat || !isPasteKey(e)) return;
      const field = editableField(e.target);
      if (!field) return;
      clearTimeout(waiting);
      waiting = setTimeout(() => {
        waiting = undefined;
        if (document.activeElement === field || field.contains(document.activeElement)) pasteFromCore(field);
      }, PASTE_WAIT_MS);
    },
    true,
  );
  document.addEventListener(
    "paste",
    (e) => {
      clearTimeout(waiting);
      waiting = undefined;
      const field = editableField(e.target);
      if (!field) return;
      const fixed = utf8ReadAsLatin1(e.clipboardData?.getData("text/plain") ?? "");
      if (fixed !== null && !e.clipboardData?.types.includes("text/html")) {
        e.preventDefault();
        document.execCommand("insertText", false, fixed);
        return;
      }
      if (!pasteIsEmpty(e.clipboardData)) return;
      e.preventDefault();
      pasteFromCore(field);
    },
    true,
  );
}

// What floats over the window: the right-click menu, one dialog at a time and the error toast, drawn by
// components/Overlays.tsx.

import { createSignal } from "solid-js";
import type { IconName } from "../components/Icon";
import { errorText, type ChatRow } from "./core";

export type MenuItem =
  /** `hint` is the item's keyboard shortcut, shown at the right. */
  | { kind: "item"; label: string; onSelect: () => void; icon?: IconName; danger?: boolean; checked?: boolean; hint?: string }
  /** An item that opens a menu beside it (on hover, Right arrow or Enter). Its own items may nest again. */
  | { kind: "submenu"; label: string; items: MenuItem[]; icon?: IconName; hint?: string }
  | { kind: "separator" }
  | { kind: "caption"; label: string }
  /** A row of emoji (the message menu's favourite reactions) and a "+" for any other. */
  | { kind: "reactions"; keys: string[]; chosen: string[]; onSelect: (key: string) => void; onMore?: () => void };

export type ContextMenuState = { x: number; y: number; align?: "left" | "right"; items: MenuItem[] };

export type NameDialogState = {
  title: string;
  label: string;
  initial: string;
  confirm: string;
  /** The text may be left empty (a report's reason). */
  optional?: boolean;
  /** A password: hidden as it's typed, and kept as typed (not trimmed). */
  secret?: boolean;
  onSubmit: (name: string) => void;
};

export type ConfirmDialogState = {
  title: string;
  text: string;
  confirm: string;
  danger?: boolean;
  onConfirm: () => void;
  /** A second choice besides Cancel and the confirm button. */
  other?: { label: string; onSelect: () => void };
};

/** Picks a date and time; `initial` is ms since the epoch. */
export type TimeDialogState = { title: string; initial: number; confirm: string; onSubmit: (at: number) => void };

/** Picks chats out of every chat (the core's `every_chat`); `selected` are ticked to start with. */
export type ChatPickerState = { title: string; confirm: string; selected: string[]; onSubmit: (chats: ChatRow[]) => void };

/** Merges other chats into the chat of `room` (its main room id), or takes rooms out of it. */
export type MergePickerState = { room: string; name: string };

/** Shows text that can be copied (View source). */
export type TextDialogState = { title: string; text: string };

/** Picks an emoji; `allowed` limits the choice (a network that takes only some reactions). */
export type EmojiPickerState = { title: string; allowed: string[] | null; onSelect: (emoji: string) => void };

/** A question with options to tick (all ticked to start with): "Report as ad"'s links. */
export type ChecksDialogState = {
  title: string;
  text: string;
  /** Said above the options, when there are any. */
  label: string;
  options: string[];
  confirm: string;
  onSubmit: (chosen: string[]) => void;
};

/** Settings → Translation's Gemini key: paste it, test it, save it (empty removes the saved one). */
export type GeminiKeyDialogState = { hasKey: boolean; onSave: (key: string) => void };

export type DialogState =
  | ({ kind: "geminiKey" } & GeminiKeyDialogState)
  | ({ kind: "name" } & NameDialogState)
  | ({ kind: "text" } & TextDialogState)
  | ({ kind: "emoji" } & EmojiPickerState)
  | ({ kind: "confirm" } & ConfirmDialogState)
  | ({ kind: "time" } & TimeDialogState)
  | ({ kind: "chats" } & ChatPickerState)
  | ({ kind: "merge" } & MergePickerState)
  | ({ kind: "checks" } & ChecksDialogState);

const [contextMenu, setContextMenu] = createSignal<ContextMenuState | null>(null);
const [dialog, setDialog] = createSignal<DialogState | null>(null);
const [toast, setToast] = createSignal<{ text: string; error: boolean } | null>(null);

export const overlays = { contextMenu, dialog, toast };

export function openContextMenu(state: ContextMenuState) {
  setContextMenu(state);
}
export function closeContextMenu() {
  setContextMenu(null);
}
function open(state: DialogState) {
  setContextMenu(null);
  setDialog(state);
}
export function closeDialog() {
  setDialog(null);
}
export const askForGeminiKeyDialog = (state: GeminiKeyDialogState) => open({ kind: "geminiKey", ...state });
export const askForName =(state: NameDialogState) => open({ kind: "name", ...state });
export const askToConfirm = (state: ConfirmDialogState) => open({ kind: "confirm", ...state });
export const askForTime = (state: TimeDialogState) => open({ kind: "time", ...state });
export const askForChats = (state: ChatPickerState) => open({ kind: "chats", ...state });
export const askForMerge = (state: MergePickerState) => open({ kind: "merge", ...state });
export const showText = (state: TextDialogState) => open({ kind: "text", ...state });
export const askForEmoji = (state: EmojiPickerState) => open({ kind: "emoji", ...state });
export const askToTick = (state: ChecksDialogState) => open({ kind: "checks", ...state });

/** What covers the chat screen, for what Esc and the global shortcuts leave alone: a menu, a dialog, a picker… */
const OVERLAY_SELECTOR = ".dialog-backdrop, .menu-backdrop, .top-backdrop, .media-viewer, .story-viewer, .settings-screen";

/**
 * Whether something is on top of the chat screen (so keys are its, not the screen's): a menu, a dialog, a picker, the
 * media or status viewer, search or Settings. `extra` is what the caller knows that the page's own markup doesn't tell.
 */
export function overlayOpen(extra: { viewer?: boolean; search?: boolean } = {}): boolean {
  if (contextMenu() || dialog() || extra.viewer || extra.search) return true;
  return typeof document !== "undefined" && document.querySelector(OVERLAY_SELECTOR) !== null;
}

/**
 * A dialog's key handler for Esc: runs `close` and keeps the key from the screen under the dialog, whose side pane or
 * chat selection would otherwise close with it.
 */
export function onEscape(close: () => void): (e: KeyboardEvent) => void {
  return (e) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    close();
  };
}

export type EscapeTarget = "overlay" | "selection" | "pane" | null;

/**
 * What Esc closes, topmost first: an overlay (which handles the key itself), then selecting chats, then the side pane.
 * One layer a press, so Esc never closes the pane and ends the selection together.
 */
export function escapeTarget(open: { overlay: boolean; selecting: boolean; pane: boolean }): EscapeTarget {
  if (open.overlay) return "overlay";
  if (open.selecting) return "selection";
  if (open.pane) return "pane";
  return null;
}

let toastTimer: ReturnType<typeof setTimeout> | undefined;

/** Shows a sentence for a few seconds; an error's has a red edge. */
export function showToast(text: string, error = false) {
  setToast({ text, error });
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => setToast(null), 5000);
}

/** Shows an error (a core error, or a sentence of its own) as a toast. */
export function showError(e: unknown) {
  showToast(errorText(e), true);
}

/** Runs a core command and toasts its error, if any. */
export function attempt(command: Promise<unknown>) {
  command.catch(showError);
}

/** Lets the user pick a picture file; resolves with its bytes, or null if they cancelled. */
export function pickPicture(): Promise<Uint8Array | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg,image/gif,image/webp";
    input.addEventListener("change", async () => {
      const file = input.files?.[0];
      resolve(file ? new Uint8Array(await file.arrayBuffer()) : null);
    });
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
}

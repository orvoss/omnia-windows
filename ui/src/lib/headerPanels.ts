// The chat header's icon buttons (Search, Pinned messages, Threads, Details): each opens a panel in the side pane, as
// the same items of the chat's ⋮ menu do (lib/headerMenu.ts); the open one looks pressed.

import type { IconName } from "../components/Icon";
import type { Pane } from "./panes";
import { formatShortcut } from "./platform";

export type HeaderPanel = {
  kind: "search" | "pinned" | "threads" | "details";
  label: string;
  /** The shortcut, for the tooltip. */
  shortcut?: string;
  icon: IconName;
  /** Only in the ⋮ menu when the chat is narrow, so its name keeps the space. */
  wideOnly?: boolean;
};

export const HEADER_PANELS: readonly HeaderPanel[] = [
  { kind: "search", label: "Search", shortcut: formatShortcut("Ctrl+F"), icon: "search" },
  { kind: "pinned", label: "Pinned messages", icon: "pin", wideOnly: true },
  { kind: "threads", label: "Threads", icon: "thread", wideOnly: true },
  { kind: "details", label: "Details", icon: "info" },
];

/** "Search (Ctrl+F)". */
export function panelTitle(panel: Pick<HeaderPanel, "label" | "shortcut">): string {
  return panel.shortcut ? `${panel.label} (${panel.shortcut})` : panel.label;
}

/** Whether the panel's button looks pressed: it's the panel showing. */
export function isPanelOpen(panel: Pick<HeaderPanel, "kind">, current: Pick<Pane, "kind"> | null): boolean {
  return current?.kind === panel.kind;
}

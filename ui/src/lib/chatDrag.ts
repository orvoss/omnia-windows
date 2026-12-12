// Dragging chat rows with the mouse. Pointer-based rather than the browser's own drag and drop: it behaves the same in
// WebView2 and WebKitGTK, can be cancelled with Esc, and doesn't touch the file drops the composer takes.
//
// A drop target is any element with `data-drop-folder="<id>"` (a folder row, and the chats under it) or
// `data-drop-pinned`; anywhere else in the `.room-list` is the plain list. What a drop does is chatDrop.ts.

import { createSignal } from "solid-js";
import { core } from "./core";
import { attempt } from "./overlays";
import { dragLabel, dropAction, type DropAction, type DropTarget } from "./chatDrop";
import type { ListRow } from "./folderOpen";

/** How far (px) the pointer must move before a press becomes a drag: a click stays a click. */
export const DRAG_THRESHOLD = 5;
/** The edge zone (px) of the list that scrolls it while dragging, and how fast (px per tick). */
const EDGE = 40;
const SCROLL_STEP = 14;

type Drag = { items: ListRow[]; label: string; x: number; y: number };
const [drag, setDrag] = createSignal<Drag | null>(null);
const [hover, setHover] = createSignal<DropTarget | null>(null);

/** The drag in progress (what is carried and where the pointer is), or null. */
export const dragging = drag;
/** The target the drag is over, only while dropping there would do something. */
export const dropHover = hover;

/** Whether dropping the current drag on `target` would do something. */
export const canDropOn = (target: DropTarget): boolean => {
  const d = drag();
  return d !== null && dropAction(d.items, target) !== null;
};

/** The drop target at a point of the page, if any (elements under the pointer; the ghost lets events through). */
export function targetAt(el: Element | null): DropTarget | null {
  const folder = el?.closest<HTMLElement>("[data-drop-folder]")?.dataset.dropFolder;
  if (folder) return { kind: "folder", id: folder };
  if (el?.closest("[data-drop-pinned]")) return { kind: "pinned" };
  return el?.closest(".room-list") ? { kind: "list" } : null;
}

/** Makes the change a drop stands for. The chat list comes back from the core by itself. */
export function performDrop(action: DropAction): void {
  if (action.kind === "addToFolder") attempt(core.changeSettings({ type: "addToFolder", folder: action.folder, rooms: action.rooms }));
  else if (action.kind === "pin") attempt(core.setPinned(action.rooms, true));
  else attempt(core.changeSettings({ type: "removeFromFolder", rooms: action.rooms }));
}

/** Set from a press until the button is let go (or the window loses the pointer). */
let active = false;

/**
 * A mouse press on a row: if the pointer then moves past the threshold the row (or the selected chats it is one of)
 * is dragged, and letting go over a target does that target's thing. `items` is what a drag from here carries.
 */
export function pressRow(e: MouseEvent, items: ListRow[]): void {
  if (e.button !== 0 || items.length === 0 || active) return;
  const start = { x: e.clientX, y: e.clientY };
  let started = false;
  let cancelled = false;
  let at = start;
  let timer: ReturnType<typeof setInterval> | undefined;

  const aim = () => {
    const target = targetAt(document.elementFromPoint(at.x, at.y));
    setHover(target && dropAction(items, target) ? target : null);
  };
  /** Scrolls the list while the pointer is near its top or bottom edge. */
  const scrollEdges = () => {
    const list = document.querySelector<HTMLElement>(".room-list");
    if (!list) return;
    const box = list.getBoundingClientRect();
    if (at.x < box.left || at.x > box.right) return;
    if (at.y < box.top + EDGE) list.scrollTop -= SCROLL_STEP;
    else if (at.y > box.bottom - EDGE) list.scrollTop += SCROLL_STEP;
    else return;
    aim();
  };

  function onMove(ev: MouseEvent) {
    if (cancelled) return;
    at = { x: ev.clientX, y: ev.clientY };
    if (!started) {
      if (Math.hypot(at.x - start.x, at.y - start.y) < DRAG_THRESHOLD) return;
      started = true;
      document.body.classList.add("dragging-chats");
      timer = setInterval(scrollEdges, 40);
    }
    setDrag({ items, label: dragLabel(items), x: at.x, y: at.y });
    aim();
  }
  function stopped() {
    clearInterval(timer);
    document.body.classList.remove("dragging-chats");
    setDrag(null);
    setHover(null);
  }
  function detach() {
    window.removeEventListener("mousemove", onMove, true);
    window.removeEventListener("mouseup", onUp, true);
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("blur", lost);
    active = false;
  }
  function onUp() {
    detach();
    const target = hover();
    stopped();
    if (!started) return;
    // The click that follows a drag isn't one: it would open the chat that was let go over.
    const swallow = (ev: Event) => ev.stopPropagation();
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, true), 0);
    const action = !cancelled && target ? dropAction(items, target) : null;
    if (action) performDrop(action);
  }
  /** The window lost the pointer (alt-tab): no mouse-up will come. */
  function lost() {
    detach();
    stopped();
  }
  function onKey(ev: KeyboardEvent) {
    if (ev.key !== "Escape" || !started) return;
    ev.preventDefault();
    ev.stopImmediatePropagation();
    // The button is still down: the mouse-up that follows ends it without dropping, and its click is swallowed.
    cancelled = true;
    stopped();
  }

  active = true;
  window.addEventListener("mousemove", onMove, true);
  window.addEventListener("mouseup", onUp, true);
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", lost);
}

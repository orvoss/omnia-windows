import { createSignal, onCleanup, onMount } from "solid-js";
import { railLabels } from "../lib/railLabels";
import { clampListWidth, DEFAULT_LIST_WIDTH, LIST_WIDTH_STEP, listWidth, setListWidth } from "../lib/listWidth";

/** The rail of views' width (`--views` in tokens.css), followed as its names are shown or hidden. */
function viewsWidth(): number {
  railLabels();
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--views")) || 64;
}

/** The chat list's width as shown: the chosen one, fitted to the window (follows resizes). */
export function useShownListWidth() {
  const [windowWidth, setWindowWidth] = createSignal(window.innerWidth);
  onMount(() => {
    const resized = () => setWindowWidth(window.innerWidth);
    window.addEventListener("resize", resized);
    onCleanup(() => window.removeEventListener("resize", resized));
  });
  return () => clampListWidth(listWidth(), windowWidth(), viewsWidth());
}

/** The chat list's right edge: drag to resize, arrow keys when focused, double-click to put it back. */
export function ListResizer() {
  const [dragging, setDragging] = createSignal(false);
  const fit = (px: number) => clampListWidth(px, window.innerWidth, viewsWidth());

  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startWidth = fit(listWidth());
    setDragging(true);
    const move = (m: PointerEvent) => setListWidth(fit(startWidth + m.clientX - startX));
    const up = () => {
      setDragging(false);
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  };

  const key = (e: KeyboardEvent) => {
    const step = e.key === "ArrowLeft" ? -LIST_WIDTH_STEP : e.key === "ArrowRight" ? LIST_WIDTH_STEP : 0;
    if (step === 0) return;
    e.preventDefault();
    setListWidth(fit(fit(listWidth()) + step));
  };

  return (
    <div
      class="list-resizer"
      classList={{ dragging: dragging() }}
      role="separator"
      aria-orientation="vertical"
      aria-label="Chat list width"
      aria-valuenow={fit(listWidth())}
      tabIndex={0}
      title="Drag to resize; double-click to reset"
      onPointerDown={down}
      onKeyDown={key}
      onDblClick={() => setListWidth(DEFAULT_LIST_WIDTH)}
    />
  );
}

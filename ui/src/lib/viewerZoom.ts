// The media viewer's zoom (MediaViewer.tsx): wheel and touchpad scrolling and pinching scale the photo in proportion
// to how far they move, so a Mac trackpad's many small events (and its momentum) zoom smoothly instead of a fixed step
// per event. WebKit (macOS's WKWebView) reports a pinch as `gesturechange` events with a `scale` instead.

export const MIN_ZOOM = 1;
export const MAX_ZOOM = 6;

/** Pixels per line and per page, for wheels that report in those (`deltaMode` 1 and 2). */
const LINE_PX = 16;
const PAGE_PX = 800;
/** A wheel notch (100 px) zooms by 1.15×, as the fixed step used to. */
const SCROLL_RATE = Math.log(1.15) / 100;
/** Pinching (which arrives as a wheel event with `ctrlKey`) has small deltas and zooms faster per pixel. */
const PINCH_RATE = 0.01;
/** One event never zooms by more than this many pixels' worth: momentum and fast wheels can't jump to the limit. */
const SCROLL_CLAMP = 100;
const PINCH_CLAMP = 50;

/** `zoom` kept between MIN_ZOOM and MAX_ZOOM. */
export function clampZoom(zoom: number): number {
  return Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom));
}

/** The zoom after a wheel event: `deltaY` < 0 zooms in. Kept between MIN_ZOOM and MAX_ZOOM. */
export function nextZoom(current: number, deltaY: number, deltaMode: number, ctrlKey: boolean): number {
  const px = deltaMode === 1 ? deltaY * LINE_PX : deltaMode === 2 ? deltaY * PAGE_PX : deltaY;
  const limit = ctrlKey ? PINCH_CLAMP : SCROLL_CLAMP;
  const delta = Math.max(-limit, Math.min(limit, px));
  const next = current * Math.exp(-delta * (ctrlKey ? PINCH_RATE : SCROLL_RATE));
  return clampZoom(next);
}

// The whole window's zoom (View → Zoom In / Zoom Out / Actual Size in macOS's menu bar), kept on this computer.

import { getCurrentWebview } from "@tauri-apps/api/webview";

export const MIN_UI_ZOOM = 0.8;
export const MAX_UI_ZOOM = 1.5;
const STEP = 0.1;
const KEY = "omnia.uiZoom";

export type ZoomAction = "zoom-in" | "zoom-out" | "zoom-reset";

/** The zoom after a menu action: steps of 0.1 between MIN_UI_ZOOM and MAX_UI_ZOOM, rounded so steps don't drift. */
export function stepUiZoom(current: number, action: ZoomAction): number {
  if (action === "zoom-reset") return 1;
  const next = current + (action === "zoom-in" ? STEP : -STEP);
  return Math.round(Math.max(MIN_UI_ZOOM, Math.min(MAX_UI_ZOOM, next)) * 100) / 100;
}

/** The saved zoom, or 1 (also for anything unreadable or out of range). */
export function savedUiZoom(): number {
  try {
    const value = Number(localStorage.getItem(KEY));
    return Number.isFinite(value) && value >= MIN_UI_ZOOM && value <= MAX_UI_ZOOM ? value : 1;
  } catch {
    return 1;
  }
}

/** Zooms the window's webview (or the page, where the webview can't) and remembers it. */
export async function applyUiZoom(factor: number): Promise<void> {
  try {
    if (factor === 1) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, String(factor));
  } catch {
    // Storage is unavailable: the zoom lasts until omnia closes.
  }
  const mock = import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1";
  try {
    if (mock) throw new Error("No webview in the mock");
    await getCurrentWebview().setZoom(factor);
    document.documentElement.style.removeProperty("zoom");
  } catch {
    document.documentElement.style.setProperty("zoom", factor === 1 ? "" : String(factor));
  }
}

/** Runs a zoom menu action. */
export function zoomUi(action: ZoomAction): Promise<void> {
  return applyUiZoom(stepUiZoom(savedUiZoom(), action));
}

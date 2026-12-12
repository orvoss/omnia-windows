// The Fullscreen API with WebKit's prefixed names as a fallback: macOS 12.0–12.2's WKWebView only has those.

type WebKitDocument = Document & {
  webkitFullscreenElement?: Element | null;
  webkitExitFullscreen?: () => Promise<void> | void;
};
type WebKitElement = Element & { webkitRequestFullscreen?: () => Promise<void> | void };

/** The element shown full screen, if any. */
export function fullscreenElement(doc: Document = document): Element | null {
  return doc.fullscreenElement ?? (doc as WebKitDocument).webkitFullscreenElement ?? null;
}

/** Leaves full screen. Never throws; failures are ignored. */
export async function exitFullscreen(doc: Document = document): Promise<void> {
  try {
    if (typeof doc.exitFullscreen === "function" && doc.fullscreenElement) await doc.exitFullscreen();
    else await (doc as WebKitDocument).webkitExitFullscreen?.();
  } catch {
    // Already out of full screen, or the engine refused.
  }
}

/** Shows `el` full screen. Never throws; failures are ignored. */
export async function requestFullscreen(el: Element): Promise<void> {
  try {
    if (typeof el.requestFullscreen === "function") await el.requestFullscreen();
    else await (el as WebKitElement).webkitRequestFullscreen?.();
  } catch {
    // Not allowed here (no user gesture, or not supported).
  }
}

/** Calls `handler` when full screen starts or ends (either API); returns the function that stops it. */
export function onFullscreenChange(handler: () => void, doc: Document = document): () => void {
  doc.addEventListener("fullscreenchange", handler);
  doc.addEventListener("webkitfullscreenchange", handler);
  return () => {
    doc.removeEventListener("fullscreenchange", handler);
    doc.removeEventListener("webkitfullscreenchange", handler);
  };
}

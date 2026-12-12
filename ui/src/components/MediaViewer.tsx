import { Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { Translatable } from "./Translated";
import type { Content, EventEntry } from "../lib/core";
import { core } from "../lib/core";
import { isGifMedia } from "../lib/gifs";
import { fileUrl, streamUrl } from "../lib/media";
import { clock, dayLabel } from "../lib/format";
import { showError, showToast } from "../lib/overlays";
import { session, setViewing } from "../lib/session";
import { exitFullscreen, fullscreenElement } from "../lib/fullscreen";
import { isMac } from "../lib/platform";
import { isTyping } from "../lib/chatShortcuts";
import { clampZoom, nextZoom } from "../lib/viewerZoom";
import { Icon } from "./Icon";
import { saveFile } from "./MessageContent";
import { VideoPlayer } from "./VideoPlayer";
import "./MediaViewer.css";

type Viewable = EventEntry & { content: Extract<Content, { type: "image" | "video" }> };

/** The chat's photos and videos, oldest first: the viewer's gallery. */
function gallery(): Viewable[] {
  return session.timeline.filter(
    (e): e is Viewable => e.kind === "event" && (e.content.type === "image" || e.content.type === "video"),
  );
}

/** Opens a message's file in the system's default app. */
async function openWith(key: string, filename: string) {
  try {
    await core.openMediaWith(key, filename);
  } catch (e) {
    showError(e);
  }
}

/** Draws the photo again (with `crossorigin`, and its own query so the first load's answer isn't reused) as a PNG. */
async function renderPng(url: string): Promise<Blob> {
  const image = new Image();
  image.crossOrigin = "anonymous";
  image.src = `${url}?copy=1`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  canvas.getContext("2d")!.drawImage(image, 0, 0);
  return new Promise<Blob>((done, fail) => canvas.toBlob((b) => (b ? done(b) : fail(new Error("Couldn't copy the picture"))), "image/png"));
}

/**
 * Puts a photo on the clipboard. Animated GIFs go straight to the core so macOS (`com.compuserve.gif`) and Linux keep
 * their animation instead of flattening to a single PNG frame. For still photos, try the web clipboard first (called
 * straight from the click: WebKit only allows the clipboard write during the click, with a ClipboardItem taking the
 * PNG's promise), falling back to the core where that isn't supported (or fails).
 */
async function copyImage(media: { key: string; encrypted: boolean; mime?: string | null }, filename?: string | null) {
  if (!isGifMedia(media.mime, filename)) {
    try {
      const url = fileUrl(media);
      if (!url || typeof ClipboardItem === "undefined" || !navigator.clipboard?.write) throw new Error("No web clipboard for pictures");
      const png = renderPng(url);
      png.catch(() => {});
      await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
      showToast("Copied");
      return;
    } catch (e) {
      console.warn(e);
    }
  }
  try {
    await core.copyMediaImage(media.key);
    showToast("Copied");
  } catch (e) {
    console.warn(e);
    showError("Couldn't copy the picture");
  }
}

/** macOS: the Share sheet for a message's file, under the button that opened it. */
async function share(e: MouseEvent, key: string, filename: string) {
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
  try {
    await core.shareMedia(key, filename, rect.left + rect.width / 2, rect.bottom);
  } catch (err) {
    showError(err);
  }
}

/** macOS: shows a message's file in Quick Look. */
async function quickLook(key: string, filename: string) {
  try {
    await core.quickLookMedia(key, filename);
  } catch (e) {
    showError(e);
  }
}

/** The photo or video picked in the chat, over the whole window: zoom (wheel, double-click) and pan (drag), the
 * chat's other media with the arrow buttons (and the arrow keys on photos; on a video they skip), Copy (photos),
 * Open with, Save, Esc to close. On macOS also Share and Quick Look (Space on a photo; on a video Space is left to the
 * player's buttons). */
export function MediaViewer() {
  const list = createMemo(() => (session.viewing() ? gallery() : []));
  const index = createMemo(() => list().findIndex((e) => e.id === session.viewing()));
  const current = () => list()[index()] ?? null;
  const [zoom, setZoom] = createSignal(1);
  const [offset, setOffset] = createSignal({ x: 0, y: 0 });
  const mac = isMac();

  createEffect(on(() => session.viewing(), () => {
    setZoom(1);
    setOffset({ x: 0, y: 0 });
  }));

  function step(by: number) {
    const next = list()[index() + by];
    if (next) setViewing(next.id);
  }

  function onKey(e: KeyboardEvent) {
    if (!session.viewing()) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      // In full screen the first Esc only leaves it.
      if (fullscreenElement()) void exitFullscreen();
      else setViewing(null);
    } else if (current()?.content.type === "video") {
      // The video player skips with the arrows; the gallery steps with the on-screen buttons.
    } else if (e.key === "ArrowLeft") {
      step(-1);
    } else if (e.key === "ArrowRight") {
      step(1);
    } else if (mac && e.key === " " && !e.repeat && !isTyping(e.target) && (e.target as Element | null)?.tagName !== "BUTTON") {
      const entry = current();
      if (!entry) return;
      e.preventDefault();
      e.stopPropagation();
      void quickLook(entry.content.media.key, entry.content.filename);
    }
  }
  window.addEventListener("keydown", onKey, true);
  onCleanup(() => window.removeEventListener("keydown", onKey, true));

  function wheel(e: WheelEvent) {
    e.preventDefault();
    const next = nextZoom(zoom(), e.deltaY, e.deltaMode, e.ctrlKey);
    setZoom(next);
    if (next === 1) setOffset({ x: 0, y: 0 });
  }

  // WebKit's pinch: `gesturechange` with the scale since the pinch began.
  type GestureEvent = Event & { scale: number };
  function pinchable(img: HTMLImageElement) {
    let base = 1;
    const start = (e: Event) => {
      e.preventDefault();
      base = zoom();
    };
    const change = (e: Event) => {
      e.preventDefault();
      const next = clampZoom(base * (e as GestureEvent).scale);
      setZoom(next);
      if (next === 1) setOffset({ x: 0, y: 0 });
    };
    img.addEventListener("gesturestart", start);
    img.addEventListener("gesturechange", change);
    onCleanup(() => {
      img.removeEventListener("gesturestart", start);
      img.removeEventListener("gesturechange", change);
    });
  }

  function drag(e: PointerEvent) {
    if (zoom() === 1 || e.button !== 0) return;
    const from = offset();
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => setOffset({ x: from.x + m.clientX - e.clientX, y: from.y + m.clientY - e.clientY });
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
  }

  return (
    <Show when={current()}>
      {(entry) => (
        <div class="media-viewer" role="dialog" aria-label="Photo or video" onClick={(e) => e.target === e.currentTarget && setViewing(null)}>
          <div class="viewer-top">
            <div class="viewer-who">
              <span class="viewer-name">{entry().senderName}</span>
              <span class="viewer-time">
                {dayLabel(entry().timestamp)}, {clock(entry().timestamp)}
              </span>
            </div>
            <Show when={entry().content.type === "image"}>
              <button class="viewer-button" aria-label="Copy" title="Copy" onClick={() => copyImage(entry().content.media, entry().content.filename)}>
                <Icon name="copy" />
              </button>
            </Show>
            <Show when={mac}>
              <button class="viewer-button" aria-label="Quick Look" title="Quick Look" onClick={() => quickLook(entry().content.media.key, entry().content.filename)}>
                <Icon name="eye" />
              </button>
              <button class="viewer-button" aria-label="Share" title="Share" onClick={(e) => share(e, entry().content.media.key, entry().content.filename)}>
                <Icon name="share" />
              </button>
            </Show>
            <button class="viewer-button" aria-label="Open with" title="Open with" onClick={() => openWith(entry().content.media.key, entry().content.filename)}>
              <Icon name="openWith" />
            </button>
            <button class="viewer-button" aria-label="Save" title="Save" onClick={() => saveFile(entry().content.media, entry().content.filename)}>
              <Icon name="download" />
            </button>
            <button class="viewer-button" aria-label="Close" onClick={() => setViewing(null)}>
              <Icon name="close" />
            </button>
          </div>
          <div class="viewer-stage" onClick={(e) => e.target === e.currentTarget && setViewing(null)}>
            <Switch>
              <Match when={entry().content.type === "image"}>
                <img
                  ref={pinchable}
                  class="viewer-image"
                  src={fileUrl(entry().content.media) ?? ""}
                  alt={entry().content.caption ?? entry().content.filename}
                  draggable={false}
                  style={{ transform: `translate(${offset().x}px, ${offset().y}px) scale(${zoom()})`, cursor: zoom() > 1 ? "grab" : "zoom-in" }}
                  onWheel={wheel}
                  onPointerDown={drag}
                  onDblClick={() => {
                    setZoom(zoom() > 1 ? 1 : 2.5);
                    setOffset({ x: 0, y: 0 });
                  }}
                />
              </Match>
              <Match when={entry().content.type === "video"}>
                <Show when={entry().id} keyed>
                  {/* A new player for each video, so it starts at 0:00 with its own state. */}
                  <VideoPlayer src={streamUrl(entry().content.media) ?? ""} />
                </Show>
              </Match>
            </Switch>
          </div>
          <Show when={index() > 0}>
            <button class="viewer-step previous" aria-label="Previous" onClick={() => step(-1)}>
              <Icon name="chevronLeft" size={28} />
            </button>
          </Show>
          <Show when={index() < list().length - 1}>
            <button class="viewer-step next" aria-label="Next" onClick={() => step(1)}>
              <Icon name="chevronRight" size={28} />
            </button>
          </Show>
          <Show when={!entry().reel?.hideCaption && entry().content.caption}>
            <div class="viewer-caption selectable">
              <Translatable text={entry().content.caption} html={(entry().content as { captionHtml?: string | null }).captionHtml} own={entry().own}>
                {entry().content.caption}
              </Translatable>
            </div>
          </Show>
        </div>
      )}
    </Show>
  );
}

import { Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { LinkPreview } from "../lib/core";
import { linkPreviewsOn, previewIfOn, previewImage, siteOf } from "../lib/linkPreviews";
import { attempt } from "../lib/overlays";

/**
 * The preview card of a text message's link. The bridge's own preview (`bridge`, from the event) comes first, and an
 * empty list means none; with none sent, the first link (`url`) is asked of the homeserver once the message is near the
 * screen.
 */
export function LinkPreviewCard(props: { url: string | null; bridge?: LinkPreview[] | null }) {
  let box!: HTMLDivElement;
  const [asked, setAsked] = createSignal<LinkPreview | null>(null);
  const [near, setNear] = createSignal(false);
  onMount(() => {
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        observer.disconnect();
        setNear(true);
      },
      { rootMargin: "300px" },
    );
    observer.observe(box);
    onCleanup(() => observer.disconnect());
  });
  // Asked once the message is near the screen, and only while link previews are on (nothing is asked while they're off).
  createEffect(() => {
    const url = props.url;
    if (!near() || !linkPreviewsOn() || props.bridge || !url) return;
    previewIfOn(url).then((p) => props.url === url && setAsked(p));
  });
  const preview = () => (!linkPreviewsOn() ? null : props.bridge ? (props.bridge[0] ?? null) : asked());
  const image = () => (preview() ? previewImage(preview()!, 384) : null);
  return (
    <div ref={box} class="link-preview-anchor">
      <Show when={preview()}>
        {(p) => (
          <a
            class="link-preview"
            href={p().url}
            onClick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              attempt(openUrl(p().url));
            }}
          >
            <Show when={image()}>
              <img class="link-preview-image" src={image()!} alt="" loading="lazy" draggable={false} />
            </Show>
            <span class="link-preview-text">
              <span class="link-preview-site">{p().siteName ?? siteOf(p().url)}</span>
              <Show when={p().title}>
                <span class="link-preview-title">{p().title}</span>
              </Show>
              <Show when={p().description}>
                <span class="link-preview-description">{p().description}</span>
              </Show>
            </span>
          </a>
        )}
      </Show>
    </div>
  );
}

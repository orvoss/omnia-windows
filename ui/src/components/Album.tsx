import { For, Show, createSignal } from "solid-js";
import type { EventEntry } from "../lib/core";
import { fileUrl } from "../lib/media";
import { duration, MEDIA_MAX } from "../lib/messages";
import { nsfwMode } from "../lib/nsfw";
import { setViewing } from "../lib/session";
import { Icon } from "./Icon";
import "./Album.css";

/** Photos and videos sent together as a grid (lib/albums.ts); a tile opens the media viewer at that item. */
export function Album(props: { items: EventEntry[] }) {
  const columns = () => (props.items.length <= 4 ? 2 : 3);
  return (
    <div
      class="album"
      style={{ width: `${MEDIA_MAX.width}px`, "grid-template-columns": `repeat(${columns()}, 1fr)` }}
    >
      <For each={props.items}>
        {(item, i) => <Tile item={item} wide={props.items.length === 3 && i() === 0} />}
      </For>
    </div>
  );
}

function Tile(props: { item: EventEntry; wide: boolean }) {
  const content = () => props.item.content;
  const media = () => {
    const c = content();
    return c.type === "image" ? (c.thumbnail ?? c.media) : c.type === "video" ? c.thumbnail : null;
  };
  const alt = () => {
    const c = content();
    return c.type === "image" || c.type === "video" ? (c.caption ?? c.filename) : "";
  };
  const length = () => {
    const c = content();
    return c.type === "video" ? duration(c.durationMs) : null;
  };
  const [failed, setFailed] = createSignal(false);
  const [revealed, setRevealed] = createSignal(false);
  const hidden = () => nsfwMode() && !revealed();
  const src = () => fileUrl(media(), 320);
  return (
    <button
      class="album-tile"
      classList={{ wide: props.wide, blurred: hidden() }}
      onClick={() => (hidden() ? setRevealed(true) : setViewing(props.item.id))}
      aria-label={hidden() ? "Show hidden media" : alt()}
    >
      <Show when={src() && !failed()} fallback={<span class="picture-missing">{content().type === "video" ? "Video" : "Photo"}</span>}>
        <img src={src()!} alt={alt()} loading="lazy" draggable={false} onError={() => setFailed(true)} />
      </Show>
      <Show when={hidden()}>
        <span class="show-media">Show</span>
      </Show>
      <Show when={content().type === "video" && !hidden()}>
        <span class="play-mark">
          <Icon name="play" size={22} />
        </span>
        <Show when={length()}>
          <span class="video-length">{length()}</span>
        </Show>
      </Show>
    </button>
  );
}

import { For, Show, createEffect, createMemo, createRenderEffect, createSignal, on } from "solid-js";
import type { Network } from "../lib/core";
import { initials, letterColours } from "../lib/format";
import { pageIsLight } from "../lib/appearance";
import { thumbnailUrl } from "../lib/media";
import { session } from "../lib/session";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import "./Avatar.css";

/**
 * A round avatar: the photo (an `mxc://` URL, through the `omnia-media` protocol), else the initials or a folder,
 * with the chat's network badge at the bottom right. The initials show until the photo has loaded, and stay if it
 * can't be.
 */
export function Avatar(props: {
  id: string;
  name: string;
  avatar?: string | null;
  size?: number;
  network?: Network | null;
  /** Several networks' badges (a merged chat's), overlapping, instead of `network`. */
  networks?: Network[];
  folder?: boolean;
  /** A picture's URL to show instead of `avatar`'s (Telegram profiles' from omnia's server). */
  src?: string | null;
}) {
  const size = () => props.size ?? 46;
  // The badge is 18 on the phone's 52 avatar (it was 22): a little over a third of the avatar.
  const badge = () => Math.max(14, Math.round(size() * (18 / 52)));
  // Memoised so updates to a room's other fields (unread, preview, ...) don't reset `loaded` when the photo URL
  // hasn't changed; otherwise the unchanged `<img>` never fires `onLoad` again and stays hidden behind initials.
  const src = createMemo(() => (props.folder ? null : props.src !== undefined ? props.src : thumbnailUrl(props.avatar, size())));
  const [loaded, setLoaded] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  let img: HTMLImageElement | undefined;
  createRenderEffect(on(src, () => (setLoaded(false), setFailed(false)), { defer: true }));
  // A cached image whose `src` changed synchronously may already be complete by the time effects run.
  createEffect(() => {
    if (!failed() && src() && img && img.complete && img.naturalWidth > 0) setLoaded(true);
  });
  // Retry a photo that failed while offline (e.g. startup before Tailscale connects) once sync is running again.
  createEffect(
    on(
      session.sync,
      (state) => {
        if (state === "running" && failed()) {
          setFailed(false);
          setLoaded(false);
        }
      },
      { defer: true },
    ),
  );
  return (
    <div class="avatar-wrap" style={{ width: `${size()}px`, height: `${size()}px` }}>
      <div
        class="avatar"
        classList={{ folder: props.folder }}
        style={{
          "font-size": `${Math.round(size() * 0.4)}px`,
          ...(props.folder || loaded() ? {} : letterColours(props.id, pageIsLight())),
        }}
        aria-hidden="true"
      >
        <Show when={props.folder} fallback={<Show when={!loaded()}>{initials(props.name)}</Show>}>
          <Icon name="folder" size={Math.round(size() * 0.5)} />
        </Show>
        <Show when={!failed() && src()}>
          {(url) => (
            <img
              ref={img}
              class="avatar-photo"
              classList={{ shown: loaded() }}
              src={url()}
              alt=""
              draggable={false}
              decoding="async"
              onLoad={() => setLoaded(true)}
              onError={() => setFailed(true)}
            />
          )}
        </Show>
      </div>
      <Show when={props.networks && props.networks.length > 0} fallback={
        <Show when={props.network}>
          {(network) => (
            <span class="avatar-badge">
              <NetworkBadge network={network()} size={badge()} />
            </span>
          )}
        </Show>
      }>
        <span class="avatar-badge many">
          <For each={props.networks}>{(network) => <NetworkBadge network={network} size={badge()} />}</For>
        </span>
      </Show>
    </div>
  );
}

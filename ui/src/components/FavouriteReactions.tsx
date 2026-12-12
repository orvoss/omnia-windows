import { For, createEffect, createSignal, on } from "solid-js";
import { errorText } from "../lib/core";
import { Icon } from "./Icon";
import { askForEmoji } from "../lib/overlays";
import { favourites, movedFavourite, setFavourites, toggledFavourite } from "../lib/reactionFavourites";

/**
 * The favourite reactions in Settings: the ✕ that shows on hover or focus takes one out (a click on the emoji does
 * nothing), drag it over another to move it there (the phone's hold and drag). The new order is saved when it's let go. Pointer events, not the browser's drag and drop, which the
 * window's file drop handling takes over on Windows.
 */
export function FavouriteReactions(props: { onError: (message: string) => void }) {
  const [order, setOrder] = createSignal<string[]>(favourites());
  const [dragged, setDragged] = createSignal<string | null>(null);
  // Follows the synced list, unless it's being dragged.
  createEffect(on(favourites, (list) => dragged() === null && setOrder(list)));

  const save = (list: string[]) => setFavourites(list).catch((x) => props.onError(errorText(x)));

  function down(e: PointerEvent, emoji: string) {
    if (e.button !== 0) return;
    const startX = e.clientX;
    const startY = e.clientY;
    const move = (m: PointerEvent) => {
      if (!dragged() && Math.hypot(m.clientX - startX, m.clientY - startY) < 5) return;
      setDragged(emoji);
      const target = (document.elementFromPoint(m.clientX, m.clientY) as HTMLElement | null)?.closest<HTMLElement>("[data-reaction]")?.dataset.reaction;
      if (target) setOrder((list) => movedFavourite(list, emoji, target));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      const wasDragged = dragged() !== null;
      setDragged(null);
      if (wasDragged && order().join() !== favourites().join()) save(order());
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  }

  return (
    <div class="settings-reactions">
      <For each={order()}>
        {(emoji) => (
          <span class="favourite">
            <button class="reaction-choice" classList={{ dragging: dragged() === emoji }} data-reaction={emoji} title="Drag to move" onPointerDown={(e) => down(e, emoji)}>
              {emoji}
            </button>
            <button
              class="favourite-remove"
              aria-label={`Take ${emoji} out of the favourites`}
              title="Take out"
              disabled={favourites().length <= 1}
              onClick={() => save(toggledFavourite(favourites(), emoji))}
            >
              <Icon name="close" size={11} />
            </button>
          </span>
        )}
      </For>
      <button
        class="reaction-choice more"
        aria-label="Add a favourite"
        title="Add"
        onClick={() =>
          askForEmoji({
            title: "Add a favourite reaction",
            allowed: null,
            onSelect: (emoji) => !favourites().includes(emoji) && save(toggledFavourite(favourites(), emoji)),
          })
        }
      >
        +
      </button>
    </div>
  );
}

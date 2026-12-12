import { For, Show, createEffect, createSignal, on, onCleanup } from "solid-js";
import { closeReactPopover, popoverPosition, reactPopover, showReactPicker } from "../lib/reactPopover";
import { EmojiPicker } from "./EmojiPicker";
import { Icon } from "./Icon";
import "./ReactPopover.css";

/**
 * The popover over a message's React button: the favourite reactions and a "+" that swaps it for the emoji picker (the
 * composer's, anchored here instead of a full-screen dialog). A click anywhere else, or Esc, closes it.
 */
export function ReactPopover() {
  return (
    <Show when={reactPopover()}>
      <Popover />
    </Show>
  );
}

function Popover() {
  let element!: HTMLDivElement;
  const [position, setPosition] = createSignal<{ left: number; top: number }>({ left: 0, top: 0 });
  const state = () => reactPopover()!;

  // Placed under the button (above when there's no room), again when it grows into the picker.
  createEffect(
    on(
      () => state().picker,
      () =>
        queueMicrotask(() => {
          if (!element) return;
          const box = element.getBoundingClientRect();
          setPosition(popoverPosition(state().anchor, box, { width: window.innerWidth, height: window.innerHeight }));
        }),
    ),
  );

  const outside = (e: MouseEvent) => {
    if (!element.contains(e.target as Node)) closeReactPopover();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    closeReactPopover();
  };
  window.addEventListener("mousedown", outside, true);
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("resize", closeReactPopover);
  onCleanup(() => {
    window.removeEventListener("mousedown", outside, true);
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("resize", closeReactPopover);
  });

  function pick(key: string) {
    const choose = state().onSelect;
    closeReactPopover();
    choose(key);
  }

  return (
    <div class="react-popover" classList={{ picking: state().picker }} role="dialog" aria-label="React" ref={element} style={{ left: `${position().left}px`, top: `${position().top}px` }}>
      <Show
        when={state().picker}
        fallback={
          <div class="react-popover-row">
            <For each={state().keys}>
              {(key) => (
                <button class="reaction-choice" classList={{ chosen: state().chosen.includes(key) }} aria-label={`React with ${key}`} onClick={() => pick(key)}>
                  {key}
                </button>
              )}
            </For>
            <button class="reaction-choice more" aria-label="More reactions" title="More reactions" onClick={showReactPicker}>
              <Icon name="plus" size={18} />
            </button>
          </div>
        }
      >
        <EmojiPicker allowed={state().allowed} onSelect={pick} />
      </Show>
    </div>
  );
}

import { For, Show, createEffect, createSignal } from "solid-js";
import { errorText } from "../lib/core";
import { pageIsLight } from "../lib/appearance";
import {
  MAX_DIM,
  PRESETS,
  chatThemes,
  clampDim,
  closeChatThemePicker,
  normalizeHexColor,
  paletteFor,
  setChatColor,
  setChatPhoto,
  setChatPhotoDim,
  themeDialogRoom,
} from "../lib/chatTheme";
import { pickPicture } from "../lib/overlays";
import "./ChatThemeDialog.css";

/** A chat's ⋮ menu → Chat theme (the phone's `OmniaChatThemeSheet`): omnia's own colours, nine preset colours, or a
 * photo behind the messages. Applies as it's picked. */
export function ChatThemeDialog() {
  return <Show when={themeDialogRoom()}>{(room) => <Picker room={room()} />}</Show>;
}

function Picker(props: { room: string }) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const current = () => chatThemes()[props.room] ?? null;

  async function run(work: Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await work;
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function photo() {
    const bytes = await pickPicture();
    if (bytes) await run(setChatPhoto(props.room, bytes));
  }

  // Each swatch shows the colour your bubbles will be.
  const shown = (color: string) => paletteFor(color, !pageIsLight())?.myBubble ?? color;
  // Custom Colour: the swatch and the hex box follow each other; the colour applies with Apply (or Enter).
  const [hex, setHex] = createSignal(current()?.color ?? PRESETS[0].color);
  const [hexInvalid, setHexInvalid] = createSignal(false);
  createEffect(() => {
    const color = current()?.color;
    if (color) setHex(color);
  });
  const swatchValue = () => (normalizeHexColor(hex())?.toLowerCase() ?? "#000000");
  function applyHex() {
    const color = normalizeHexColor(hex());
    setHexInvalid(color === null);
    if (color) {
      setHex(color);
      void run(setChatColor(props.room, color));
    }
  }

  // Photo Dim: the readout follows the slider while it's dragged; the chat's theme is written when it's let go.
  const [dragging, setDragging] = createSignal<number | null>(null);
  const dimShown = () => dragging() ?? clampDim(current()?.dim);
  const percent = (dim: number) => `${Math.round(dim * 100)}%`;
  function commitDim(value: string) {
    const dim = clampDim(Number(value) / 100);
    setDragging(null);
    if (dim !== clampDim(current()?.dim)) void run(setChatPhotoDim(props.room, dim));
  }

  const picked = (color: string) => !!current() && !current()!.wallpaper && current()!.color === color;

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeChatThemePicker()}>
      <div
        class="dialog chat-theme-dialog"
        role="dialog"
        aria-label="Chat theme"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            closeChatThemePicker();
          }
        }}
      >
        <h2>Chat theme</h2>
        <p class="settings-note">Colours the bubbles, background and buttons of this chat. It's the same on your other devices.</p>
        <div class="chat-theme-swatches" role="radiogroup" aria-label="Colour">
          <button role="radio" aria-checked={!current()} class="chip" classList={{ selected: !current() }} disabled={busy()} onClick={() => run(setChatColor(props.room, null))}>
            omnia
          </button>
          <For each={PRESETS}>
            {(preset) => (
              <button
                role="radio"
                aria-checked={picked(preset.color)}
                class="swatch"
                classList={{ selected: picked(preset.color) }}
                style={{ background: shown(preset.color) }}
                aria-label={preset.name}
                title={preset.name}
                disabled={busy()}
                onClick={() => run(setChatColor(props.room, preset.color))}
              />
            )}
          </For>
          <button class="chip" classList={{ selected: !!current()?.wallpaper }} disabled={busy()} onClick={photo}>
            {busy() ? "Working…" : "Photo…"}
          </button>
        </div>
        <div class="chat-theme-custom">
          <label for="chat-theme-custom-hex">Custom Colour</label>
          <div class="chat-theme-custom-row">
            <input
              type="color"
              class="chat-theme-custom-swatch"
              aria-label="Custom Colour picker"
              value={swatchValue()}
              disabled={busy()}
              onInput={(e) => {
                setHex(e.currentTarget.value.toUpperCase());
                setHexInvalid(false);
              }}
              onChange={applyHex}
            />
            <input
              id="chat-theme-custom-hex"
              type="text"
              class="chat-theme-custom-hex"
              value={hex()}
              maxLength={7}
              spellcheck={false}
              placeholder="#RRGGBB"
              aria-invalid={hexInvalid()}
              aria-describedby={hexInvalid() ? "chat-theme-custom-hint" : undefined}
              disabled={busy()}
              onInput={(e) => {
                setHex(e.currentTarget.value);
                setHexInvalid(false);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  applyHex();
                }
              }}
            />
            <button class="button" disabled={busy()} onClick={applyHex}>
              Apply
            </button>
          </div>
          <Show when={hexInvalid()}>
            <small id="chat-theme-custom-hint" class="chat-theme-hint" role="alert">
              Use six hex digits, like #1A73E8.
            </small>
          </Show>
        </div>
        <Show when={current()?.wallpaper}>
          <div class="chat-theme-dim">
            <label for="chat-theme-dim-slider">Photo Dim</label>
            <div class="chat-theme-dim-row">
              <input
                id="chat-theme-dim-slider"
                type="range"
                min="0"
                max={Math.round(MAX_DIM * 100)}
                step="5"
                value={Math.round(dimShown() * 100)}
                aria-valuetext={percent(dimShown())}
                disabled={busy()}
                onInput={(e) => setDragging(clampDim(Number(e.currentTarget.value) / 100))}
                onChange={(e) => commitDim(e.currentTarget.value)}
              />
              <output for="chat-theme-dim-slider">{percent(dimShown())}</output>
            </div>
          </div>
          <small class="settings-note">The colours are made from the photo. Pick a colour or omnia to take it away.</small>
        </Show>
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="dialog-buttons">
          <button class="button" onClick={closeChatThemePicker}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}

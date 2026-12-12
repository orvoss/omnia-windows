import { For, Show, createSignal } from "solid-js";
import { core, errorText } from "../lib/core";
import {
  DEFAULT_APPEARANCE,
  SLOTS,
  appearance,
  parseTyped,
  presetArgb,
  setAppearance,
  shownHex,
  type Appearance,
  type ColorSlot,
  type Theme,
} from "../lib/appearance";
import { hasThemeToSave, importThemeFile, library, offeredThemes, removeTheme, saveAsTheme, savedThemeNameProblem } from "../lib/themes";
import { forcesMode, syncedForm, type LibraryTheme, type VsCodeTheme } from "../lib/vscode-theme";
import { ThemePicker } from "./ThemePicker";
import { openContextMenu } from "../lib/overlays";
import { reactionAnimation, setReactionAnimation } from "../lib/reactionBurst";
import { cleanLayout, setCleanLayout } from "../lib/layoutStyle";
import { systemThemeLabel } from "../lib/platform";
import "./AppearanceSettings.css";

export const THEMES: { theme: Theme; label: string }[] = [
  { theme: "system", label: systemThemeLabel() },
  { theme: "light", label: "Light" },
  { theme: "dark", label: "Dark" },
];

/**
 * Settings → Colours and chat style, like the phone's `OmniaAppearanceDialog`: the accent, both bubbles, the
 * backgrounds and whether messages show their time (synced with the phone, the newest change wins), and the theme
 * (this computer's). Every change applies straight away.
 */
export function AppearanceSettings(props: { theme: Theme; onTheme: (theme: Theme) => void; onError: (message: string | null) => void }) {
  // The slot whose custom colour is being typed.
  const [custom, setCustom] = createSignal<ColorSlot | null>(null);
  const [typed, setTyped] = createSignal("");

  async function update(change: (a: Appearance) => Appearance) {
    const before = appearance();
    const next = change(before);
    setAppearance(next);
    props.onError(null);
    try {
      await core.setAppearance(next);
    } catch (e) {
      setAppearance(before);
      props.onError(errorText(e));
    }
  }

  const pick = (slot: ColorSlot, color: string | null) => update((a) => ({ ...a, [slot]: color }));

  // VS Code colour themes: the one in use syncs; a .vsix with several themes asks which (all are imported).
  const [choices, setChoices] = createSignal<LibraryTheme[] | null>(null);
  const [importing, setImporting] = createSignal(false);
  const selectTheme = (theme: VsCodeTheme | null) => update((a) => ({ ...a, theme: theme && syncedForm(theme) }));
  let fileInput!: HTMLInputElement;

  async function importFile(file: File) {
    props.onError(null);
    setChoices(null);
    setImporting(true);
    try {
      const themes = await importThemeFile(file);
      if (themes.length === 0) props.onError("That file isn't a VS Code colour theme (.json) or an extension with themes (.vsix).");
      else if (themes.length === 1) selectTheme(themes[0]);
      else setChoices(themes);
    } catch (e) {
      props.onError(errorText(e));
    } finally {
      setImporting(false);
    }
  }

  // Saving the theme and colours in use as a new theme: the name being typed, or null.
  const [saveName, setSaveName] = createSignal<string | null>(null);
  const [saving, setSaving] = createSignal(false);
  const replaces = () => {
    const name = saveName()?.trim();
    return !!name && library().some((t) => t.name === name);
  };

  async function submitSave(e: Event) {
    e.preventDefault();
    const name = saveName();
    if (name === null || savedThemeNameProblem(name) || saving()) return;
    props.onError(null);
    setSaving(true);
    try {
      const theme = await saveAsTheme(appearance(), name);
      // The colours picked are in the theme now.
      await update((a) => ({ ...a, theme: syncedForm(theme), accent: null, myBubble: null, otherBubble: null, darkBackground: null, lightBackground: null }));
      setSaveName(null);
    } catch (err) {
      props.onError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  async function removeImported(theme: VsCodeTheme) {
    try {
      await removeTheme(theme.name);
      if (appearance().theme?.name === theme.name) selectTheme(null);
    } catch (err) {
      props.onError(errorText(err));
    }
  }

  function themeMenu(e: MouseEvent, theme: VsCodeTheme) {
    e.preventDefault();
    openContextMenu({
      x: e.clientX,
      y: e.clientY,
      items: [{ kind: "item", label: "Remove on every device", danger: true, onSelect: () => removeImported(theme) }],
    });
  }

  function openCustom(slot: ColorSlot) {
    setCustom(slot);
    const current = appearance()[slot];
    setTyped(current ? shownHex(current) : "");
  }

  function submitCustom(e: Event) {
    e.preventDefault();
    const slot = custom();
    const color = parseTyped(typed());
    if (!slot || !color) return;
    pick(slot, color);
    setCustom(null);
  }

  return (
    <div class="appearance-settings">
      <section>
        <div class="settings-group">
          <div class="settings-switch">
            <span class="settings-switch-text">
              Light or Dark
              <Show when={appearance().theme && forcesMode(appearance().theme!) && appearance().theme}>
                {(t) => <small>The colour theme is {t().type}, so it sets this while it's in use.</small>}
              </Show>
            </span>
            <div
              class="segmented"
              id="setting-appearance-mode"
              role="radiogroup"
              aria-label="Theme"
              classList={{ forced: !!appearance().theme && forcesMode(appearance().theme!) }}
            >
              <For each={THEMES}>
                {(t) => (
                  <button
                    role="radio"
                    aria-checked={props.theme === t.theme}
                    classList={{ selected: props.theme === t.theme }}
                    onClick={() => props.onTheme(t.theme)}
                  >
                    {t.label}
                  </button>
                )}
              </For>
            </div>
          </div>
        </div>
      </section>
      <section>
        <h3 id="setting-appearance-theme">Colour Theme</h3>
        <p class="settings-note settings-lead">
          VS Code colour themes: import a theme's .json or an extension's .vsix (e.g. from Open VSX), and it's on all your devices. T3 Code's themes follow
          light or dark; one that has only one mode sets it. Right-click an imported or saved one to remove it.
        </p>
        <div class="appearance-slot">
          <ThemePicker
            choices={offeredThemes(appearance().theme, library())}
            selected={appearance().theme}
            importing={importing()}
            onSelect={selectTheme}
            onImport={() => fileInput.click()}
            onMenu={themeMenu}
            onRemove={removeImported}
          />
          <input
            ref={fileInput}
            type="file"
            accept=".json,.jsonc,.vsix,application/json,application/zip"
            hidden
            onChange={(e) => {
              const file = e.currentTarget.files?.[0];
              e.currentTarget.value = "";
              if (file) importFile(file);
            }}
          />
          <Show when={choices()}>
            {(list) => (
              <div class="appearance-theme-choice">
                <small>It has {list().length} themes, all imported. Which one?</small>
                <ThemePicker
                  choices={list().map((theme) => ({ theme, removable: false }))}
                  selected={appearance().theme}
                  only
                  onSelect={(theme) => {
                    selectTheme(theme);
                    setChoices(null);
                  }}
                />
              </div>
            )}
          </Show>
        </div>
      </section>
      <section>
        <div class="appearance-title">
          <h3>Colours</h3>
          <div class="appearance-title-actions">
            <button
              class="button secondary appearance-save-theme"
              id="setting-appearance-save-theme"
              disabled={!hasThemeToSave(appearance()) || saveName() !== null}
              title="The colour theme with the colours picked below, as a new theme on all your devices"
              onClick={() => {
                const t = appearance().theme;
                setSaveName(t ? `${t.name} (my colours)` : "My colours");
              }}
            >
              Save as a new theme…
            </button>
            <button class="button secondary" id="setting-appearance-reset" onClick={() => update((a) => ({ ...DEFAULT_APPEARANCE, mode: a.mode }))}>
              Reset
            </button>
          </div>
        </div>
        <Show when={saveName() !== null}>
          <div class="appearance-save">
            <form class="appearance-custom" onSubmit={submitSave}>
              <input
                class="field"
                placeholder="Theme name"
                aria-label="The new theme's name"
                maxLength={80}
                value={saveName() ?? ""}
                onInput={(e) => setSaveName(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    setSaveName(null);
                  }
                }}
                ref={(el) =>
                  queueMicrotask(() => {
                    el.focus();
                    el.select();
                  })
                }
              />
              <button class="button" type="submit" disabled={saving() || !!savedThemeNameProblem(saveName() ?? "")}>
                {saving() ? "Saving…" : replaces() ? "Replace" : "Save"}
              </button>
              <button class="button quiet" type="button" onClick={() => setSaveName(null)}>
                Cancel
              </button>
            </form>
            <small classList={{ error: !!savedThemeNameProblem(saveName() ?? "") && !!saveName()?.trim() }}>
              {(saveName()?.trim() && savedThemeNameProblem(saveName()!)) ||
                (replaces()
                  ? `Replaces your theme "${saveName()!.trim()}" on every device.`
                  : "Saved on all your devices with the colours picked below, which then go back to the theme's.")}
            </small>
          </div>
        </Show>
        <div class="settings-group">
          <div class="appearance-preview" aria-hidden="true">
            <span class="appearance-bubble other">Hey! Are we still on for tonight?</span>
            <span class="appearance-bubble own">Yes, see you at 7</span>
            <span class="appearance-link">A link looks like this</span>
          </div>
          <For each={SLOTS}>
            {(slot) => {
              const selected = () => appearance()[slot.slot];
              const isCustom = () => {
                const s = selected();
                return s !== null && !slot.presets.some((p) => presetArgb(p) === s);
              };
              return (
                <div class="appearance-slot" id={`setting-appearance-${slot.slot}`}>
                  <div class="settings-switch-text">
                    {slot.title}
                    <Show when={slot.detail}>
                      <small>{slot.detail}</small>
                    </Show>
                  </div>
                  <div class="appearance-swatches">
                    <button class="chip" classList={{ selected: selected() === null }} onClick={() => pick(slot.slot, null)}>
                      Default
                    </button>
                    <For each={slot.presets}>
                      {(preset) => (
                        <button
                          class="swatch"
                          classList={{ selected: selected() === presetArgb(preset) }}
                          style={{ background: preset }}
                          aria-label={preset}
                          title={preset}
                          onClick={() => pick(slot.slot, presetArgb(preset))}
                        />
                      )}
                    </For>
                    <Show when={isCustom()}>
                      <button
                        class="swatch selected"
                        style={{ background: shownHex(selected()!) }}
                        title={shownHex(selected()!)}
                        onClick={() => openCustom(slot.slot)}
                      />
                    </Show>
                    <button class="chip" title="Type a colour" onClick={() => openCustom(slot.slot)}>
                      #
                    </button>
                  </div>
                  <Show when={custom() === slot.slot}>
                    <form class="appearance-custom" onSubmit={submitCustom}>
                      <input
                        class="field"
                        placeholder="#8B5CF6"
                        aria-label={`${slot.title}: a colour code`}
                        value={typed()}
                        onInput={(e) => setTyped(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Escape") {
                            e.stopPropagation();
                            setCustom(null);
                          }
                        }}
                        ref={(el) => queueMicrotask(() => el.focus())}
                      />
                      <input
                        type="color"
                        class="appearance-picker"
                        aria-label={`${slot.title}: pick a colour`}
                        title="Pick a colour"
                        value={/^#?[0-9a-f]{6}$/i.test(typed().trim()) ? `#${typed().trim().replace("#", "").toLowerCase()}` : "#8b5cf6"}
                        onInput={(e) => setTyped(e.currentTarget.value.toUpperCase())}
                      />
                      <button class="button" type="submit" disabled={!parseTyped(typed())}>
                        Use
                      </button>
                      <button class="button quiet" type="button" onClick={() => setCustom(null)}>
                        Cancel
                      </button>
                    </form>
                    <Show when={typed().trim() && !parseTyped(typed())}>
                      <small class="error">A colour code is 6 hex digits, like #8B5CF6.</small>
                    </Show>
                  </Show>
                </div>
              );
            }}
          </For>
        </div>
      </section>
      <section>
        <h3>Chat Style</h3>
        <div class="settings-group">
          <label class="settings-switch" id="setting-appearance-times">
            <span class="settings-switch-text">
              Show Message Times
              <small>Off, a message's time shows when you point at it.</small>
            </span>
            <input
              type="checkbox"
              role="switch"
              checked={appearance().showMessageTimes}
              onChange={(e) => {
                const on = e.currentTarget.checked;
                update((a) => ({ ...a, showMessageTimes: on }));
              }}
            />
          </label>
          <label class="settings-switch" id="setting-appearance-animations">
            <span class="settings-switch-text">
              Google's Reaction Animations
              <small>
                On, a reaction plays Google's animated emoji (Noto Emoji, CC BY 4.0) where there is one. Off, omnia's own animation. Needs the internet.
              </small>
            </span>
            <input
              type="checkbox"
              role="switch"
              checked={reactionAnimation() === "google"}
              onChange={(e) => setReactionAnimation(e.currentTarget.checked ? "google" : "classic")}
            />
          </label>
          <label class="settings-switch" id="setting-appearance-clean">
            <span class="settings-switch-text">
              Clean Layout
              <small>On: pinned chats without a message bubble, no lines between chats, quotes inside replies. Off: Beeper's look.</small>
            </span>
            <input type="checkbox" role="switch" checked={cleanLayout()} onChange={(e) => setCleanLayout(e.currentTarget.checked)} />
          </label>
        </div>
        <p class="settings-note">
          Light or dark, colours, the colour theme and imported and saved themes are synced with your phone. The layout and the reaction animations are this
          computer's.
        </p>
      </section>
    </div>
  );
}

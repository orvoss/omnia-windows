import { For, Show, createSignal } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, errorText } from "../lib/core";
import {
  SLOTS,
  appearance,
  contentOn,
  pageIsLight,
  parseTyped,
  presetArgb,
  setAppearance,
  shownHex,
  type Appearance,
  type ColorSlot,
  type Theme,
} from "../lib/appearance";
import { hasThemeToSave, importThemeFile, library, offeredThemes, removeTheme, saveAsTheme, savedThemeNameProblem } from "../lib/themes";
import { cssColor, forcesMode, syncedForm, themeInMode, themeRoles, type LibraryTheme, type VsCodeTheme } from "../lib/vscode-theme";
import { Icon } from "./Icon";
import { ThemePicker } from "./ThemePicker";
import { OPEN_VSX_THEMES_URL, ThemeMarketplaceDialog } from "./ThemeMarketplaceDialog";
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

/** The live colour a colour-slot well displays when it's using the active theme's default. */
function defaultSlotSwatch(slot: ColorSlot, current: Appearance, light: boolean): string {
  switch (slot) {
    case "accent":
      return "var(--accent)";
    case "myBubble":
      return "var(--bubble-own)";
    case "otherBubble":
      return "var(--bubble-other)";
    case "darkBackground":
      if (!light) return "var(--canvas)";
      if (current.theme) return cssColor(themeRoles(themeInMode(current.theme, false)).canvas);
      return "#0b0b10";
    case "lightBackground":
      if (light) return "var(--canvas)";
      if (current.theme) return cssColor(themeRoles(themeInMode(current.theme, true)).canvas);
      return "#ffffff";
  }
}

/**
 * Settings → Appearance: light/dark mode, VS Code colour themes (with in-app Open VSX marketplace + local import),
 * refined per-slot colour overrides with a framed live chat preview, and chat style toggles.
 */
export function AppearanceSettings(props: { theme: Theme; onTheme: (theme: Theme) => void; onError: (message: string | null) => void }) {
  // Which colour slot's inline editor drawer is open (one at a time).
  const [openSlot, setOpenSlot] = createSignal<ColorSlot | null>(null);
  const [typed, setTyped] = createSignal("");
  const [marketplaceOpen, setMarketplaceOpen] = createSignal(false);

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

  const hasCustomColors = () => {
    const a = appearance();
    return !!(a.accent || a.myBubble || a.otherBubble || a.darkBackground || a.lightBackground);
  };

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

  function toggleSlot(slot: ColorSlot) {
    if (openSlot() === slot) {
      setOpenSlot(null);
      return;
    }
    setOpenSlot(slot);
    const current = appearance()[slot];
    setTyped(current ? shownHex(current) : "");
  }

  function pickPreset(slot: ColorSlot, hex: string) {
    setTyped(hex.toUpperCase());
    void pick(slot, presetArgb(hex));
  }

  function clearSlot(slot: ColorSlot) {
    if (openSlot() === slot) setTyped("");
    void pick(slot, null);
  }

  function submitCustom(e: Event, slot: ColorSlot) {
    e.preventDefault();
    const color = parseTyped(typed());
    if (!color) return;
    setTyped(shownHex(color));
    void pick(slot, color);
  }

  const pickerValue = () => {
    const clean = typed().trim().replace(/^#/, "");
    return /^[0-9a-f]{6}$/i.test(clean) ? `#${clean.toLowerCase()}` : "#8b5cf6";
  };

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
        <div class="appearance-title">
          <h3 id="setting-appearance-theme">Colour Theme</h3>
          <div class="appearance-title-actions">
            <button
              type="button"
              class="button secondary appearance-icon-btn"
              id="setting-appearance-marketplace"
              onClick={() => setMarketplaceOpen(true)}
            >
              <Icon name="search" size={14} />
              Browse themes…
            </button>
            <button
              type="button"
              class="button secondary appearance-icon-btn"
              title="Browse VS Code themes on Open VSX in your browser"
              onClick={() => void openUrl(OPEN_VSX_THEMES_URL).catch((e) => props.onError(errorText(e)))}
            >
              Open VSX
              <Icon name="openWith" size={13} />
            </button>
          </div>
        </div>
        <p class="settings-note settings-lead">
          VS Code colour themes sync to all your devices. Browse Open VSX in omnia, or import a theme's .json or extension's .vsix file. Right-click an
          imported or saved theme to remove it.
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
            <button
              class="button secondary"
              id="setting-appearance-reset"
              disabled={!hasCustomColors()}
              title="Reset colour overrides back to the active theme's defaults"
              onClick={() => {
                setOpenSlot(null);
                void update((a) => ({
                  ...a,
                  accent: null,
                  myBubble: null,
                  otherBubble: null,
                  darkBackground: null,
                  lightBackground: null,
                }));
              }}
            >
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

        <div class="appearance-preview-frame" aria-hidden="true">
          <div class="appearance-preview-bar">
            <span class="appearance-preview-contact">
              <span class="appearance-preview-avatar">A</span>
              <span class="appearance-preview-name">Alex</span>
            </span>
            <span class="appearance-preview-badge">2</span>
          </div>
          <div class="appearance-preview">
            <div class="appearance-bubble other">
              <span>Hey! Are we still on for tonight?</span>
              <span class="appearance-link">bistro.example/menu</span>
            </div>
            <div class="appearance-bubble own">Yes, see you at 7</div>
          </div>
        </div>

        <div class="settings-group">
          <For each={SLOTS}>
            {(slot) => {
              const selected = () => appearance()[slot.slot];
              const isOpen = () => openSlot() === slot.slot;
              const swatchColor = () => (selected() ? shownHex(selected()!) : defaultSlotSwatch(slot.slot, appearance(), pageIsLight()));
              return (
                <div class="appearance-color-row" classList={{ open: isOpen() }} id={`setting-appearance-${slot.slot}`}>
                  <div class="appearance-color-head">
                    <button
                      type="button"
                      class="appearance-color-trigger"
                      aria-expanded={isOpen()}
                      onClick={() => toggleSlot(slot.slot)}
                    >
                      <span class="settings-switch-text">
                        {slot.title}
                        <Show when={slot.detail}>
                          <small>{slot.detail}</small>
                        </Show>
                      </span>
                      <span class="appearance-color-pill" classList={{ customised: selected() !== null }}>
                        <span class="appearance-color-dot" style={{ background: swatchColor() }} />
                        <span class="appearance-color-label">{selected() ? shownHex(selected()!) : "Default"}</span>
                        <span class="appearance-color-chevron" aria-hidden="true">
                          <Icon name="chevronRight" size={14} />
                        </span>
                      </span>
                    </button>
                    <Show when={selected() !== null}>
                      <button
                        type="button"
                        class="icon-button appearance-color-clear"
                        title={`Reset ${slot.title} to default`}
                        aria-label={`Reset ${slot.title} to default`}
                        onClick={() => clearSlot(slot.slot)}
                      >
                        <Icon name="close" size={13} />
                      </button>
                    </Show>
                  </div>

                  <Show when={isOpen()}>
                    <div class="appearance-color-drawer">
                      <div class="appearance-swatches">
                        <button
                          type="button"
                          class="appearance-default-btn"
                          classList={{ selected: selected() === null }}
                          onClick={() => clearSlot(slot.slot)}
                        >
                          Default
                        </button>
                        <For each={slot.presets}>
                          {(preset) => {
                            const active = () => selected() === presetArgb(preset);
                            return (
                              <button
                                type="button"
                                class="swatch"
                                classList={{ selected: active() }}
                                style={{ background: preset, color: contentOn(presetArgb(preset)) }}
                                aria-label={preset}
                                aria-pressed={active()}
                                title={preset}
                                onClick={() => pickPreset(slot.slot, preset)}
                              >
                                <Show when={active()}>
                                  <Icon name="check" size={12} />
                                </Show>
                              </button>
                            );
                          }}
                        </For>
                      </div>

                      <form class="appearance-custom" onSubmit={(e) => submitCustom(e, slot.slot)}>
                        <span class="appearance-custom-label">Custom</span>
                        <input
                          type="color"
                          class="appearance-picker"
                          aria-label={`${slot.title}: pick a colour`}
                          title="Pick a colour"
                          value={pickerValue()}
                          onInput={(e) => {
                            const hex = e.currentTarget.value.toUpperCase();
                            setTyped(hex);
                            const parsed = parseTyped(hex);
                            if (parsed) void pick(slot.slot, parsed);
                          }}
                        />
                        <input
                          class="field appearance-hex-field"
                          placeholder="#8B5CF6"
                          aria-label={`${slot.title}: a colour code`}
                          spellcheck={false}
                          value={typed()}
                          onInput={(e) => setTyped(e.currentTarget.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Escape") {
                              e.stopPropagation();
                              setOpenSlot(null);
                            }
                          }}
                        />
                        <button class="button secondary" type="submit" disabled={!parseTyped(typed())}>
                          Apply
                        </button>
                        <Show when={typed().trim() && !parseTyped(typed())}>
                          <small class="error">Use 6 hex digits, like #8B5CF6.</small>
                        </Show>
                      </form>
                    </div>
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

      <Show when={marketplaceOpen()}>
        <ThemeMarketplaceDialog
          selected={appearance().theme}
          onSelect={selectTheme}
          onImportFile={() => fileInput.click()}
          onClose={() => setMarketplaceOpen(false)}
        />
      </Show>
    </div>
  );
}

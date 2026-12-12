import { For, Show } from "solid-js";
import { appearance } from "../lib/appearance";
import { omniaOrbs, orbBackground, themeOrb, type Orb } from "../lib/themeOrb";
import { themeInMode, type VsCodeTheme } from "../lib/vscode-theme";
import { Icon } from "./Icon";
import "./ThemePicker.css";

/** A theme to pick: its card shows its colours as an orb. `removable` ones (imported here) have a right-click menu and a ✕ on hover. */
export type ThemeChoice = { theme: VsCodeTheme; removable: boolean };

/**
 * The colour themes as cards, like T3 Code's theme picker (omnia-android's `OmniaThemePicker`): each a rounded card
 * previewing its background and accent as a shaded orb, omnia's own and T3 Code's (light and dark halves) showing both, the selected one ringed
 * in the accent, and an Import card last.
 */
export function ThemePicker(props: {
  choices: ThemeChoice[];
  selected: VsCodeTheme | null;
  /** Without omnia's own card and the Import card: only the themes (the choice among an extension's). */
  only?: boolean;
  importing?: boolean;
  onSelect: (theme: VsCodeTheme | null) => void;
  onImport?: () => void;
  onMenu?: (e: MouseEvent, theme: VsCodeTheme) => void;
  /** The ✕ on a removable theme's card. */
  onRemove?: (theme: VsCodeTheme) => void;
}) {
  return (
    <div class="theme-cards" role="radiogroup" aria-label="Colour theme">
      <Show when={!props.only}>
        <ThemeCard name="omnia" orbs={omniaOrbs(appearance())} showMode selected={!props.selected} onClick={() => props.onSelect(null)} />
      </Show>
      <For each={props.choices}>
        {(choice) => (
          <ThemeCard
            name={choice.theme.name}
            orbs={choice.theme.dark ? [themeOrb(themeInMode(choice.theme, true)), themeOrb(themeInMode(choice.theme, false))] : [themeOrb(choice.theme)]}
            showMode={!!choice.theme.dark}
            selected={props.selected?.name === choice.theme.name}
            onClick={() => props.onSelect(choice.theme)}
            onMenu={choice.removable && props.onMenu ? (e) => props.onMenu!(e, choice.theme) : undefined}
            onRemove={choice.removable && props.onRemove ? () => props.onRemove!(choice.theme) : undefined}
          />
        )}
      </For>
      <Show when={!props.only}>
        <button class="theme-card" disabled={props.importing} onClick={() => props.onImport?.()}>
          <span class="theme-orbs">
            <span class="theme-import" aria-hidden="true">
              <Icon name="plus" size={22} />
            </span>
          </span>
          <span class="theme-name">{props.importing ? "Importing…" : "Import…"}</span>
        </button>
      </Show>
    </div>
  );
}

function ThemeCard(props: { name: string; orbs: Orb[]; showMode?: boolean; selected: boolean; onClick: () => void; onMenu?: (e: MouseEvent) => void; onRemove?: () => void }) {
  const card = (
    <button role="radio" aria-checked={props.selected} class="theme-card" classList={{ selected: props.selected }} onClick={props.onClick} onContextMenu={props.onMenu}>
      <span class="theme-orbs">
        <For each={props.orbs}>
          {(orb) => (
            <span class="theme-orb-wrap" classList={{ ringed: props.selected }}>
              <span class="theme-orb" style={{ background: orbBackground(orb) }} />
              <Show when={props.showMode}>
                <span class="theme-orb-mode" title={orb.dark ? "Dark" : "Light"}>
                  <Show when={orb.dark} fallback={<Sun />}>
                    <Moon />
                  </Show>
                </span>
              </Show>
            </span>
          )}
        </For>
      </span>
      <span class="theme-name">{props.name}</span>
    </button>
  );
  return (
    <Show when={props.onRemove} fallback={card}>
      <div class="theme-card-wrap">
        {card}
        <button class="theme-remove" aria-label={`Remove ${props.name}`} title="Remove on every device" onClick={() => props.onRemove!()}>
          <Icon name="close" size={13} />
        </button>
      </div>
    </Show>
  );
}

const Moon = () => (
  <svg viewBox="0 0 24 24" width="12" height="12" fill="#fff" aria-hidden="true">
    <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />
  </svg>
);

const Sun = () => (
  <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
  </svg>
);

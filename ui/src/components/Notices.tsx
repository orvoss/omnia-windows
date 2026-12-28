import { For, Show, createSignal } from "solid-js";
import type { Network } from "../lib/core";
import { Icon, type IconName } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import "./Notices.css";

/** Something the chat list has to say: a network that needs attention, an update, this computer not being verified. */
export type Notice = {
  key: string;
  text: string;
  tone: "info" | "warning" | "problem";
  icon?: IconName;
  /** Its logo, in place of `icon`. */
  network?: Network;
  action?: { label: string; onSelect: () => void };
  onDismiss?: () => void;
};

/**
 * The notices above the chat list, in one line: the first (the most pressing), with a "+2" that opens the rest under it.
 * Opened, each one's text is shown whole; closed, the tooltip has it.
 */
export function Notices(props: { notices: Notice[] }) {
  const [open, setOpen] = createSignal(false);
  const more = () => props.notices.length - 1;
  const expanded = () => open() && more() > 0;
  const shown = () => (expanded() ? props.notices : props.notices.slice(0, 1));
  return (
    <Show when={props.notices.length > 0}>
      <div class="notices" classList={{ open: expanded() }} role="status">
        <For each={shown()}>
          {(notice, i) => (
            <div class={`notice ${notice.tone}`}>
              <Show when={notice.network} fallback={<Icon name={notice.icon ?? "info"} size={18} />}>
                {(network) => <NetworkBadge network={network()} size={18} outline={false} />}
              </Show>
              <span class="notice-text" title={notice.text}>
                {notice.text}
              </span>
              <Show when={notice.action}>
                {(action) => (
                  <button class="notice-action" onClick={() => action().onSelect()}>
                    {action().label}
                  </button>
                )}
              </Show>
              <Show when={i() === 0 && more() > 0}>
                <button
                  class="notice-more"
                  aria-expanded={expanded()}
                  aria-label={expanded() ? "Show fewer notices" : `Show ${more()} more`}
                  title={expanded() ? "Show fewer" : `Show ${more()} more`}
                  onClick={() => setOpen(!expanded())}
                >
                  {expanded() ? "Less" : `+${more()}`}
                </button>
              </Show>
              <Show when={notice.onDismiss}>
                {(dismiss) => (
                  <button class="icon-button notice-close" aria-label="Dismiss" title="Dismiss" onClick={() => dismiss()()}>
                    <Icon name="close" size={14} />
                  </button>
                )}
              </Show>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}

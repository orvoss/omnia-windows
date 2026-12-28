import { For, Show } from "solid-js";
import type { View } from "../lib/core";
import { NETWORKS } from "../lib/networks";
import { selectView, session } from "../lib/session";
import { openContextMenu, type MenuItem } from "../lib/overlays";
import {
  ALWAYS_SHOWN,
  moveRailView,
  railViewHidden,
  railVisibleViews,
  setRailViewShown,
} from "../lib/railViews";
import { railLabels, setRailLabels } from "../lib/railLabels";
import { Icon, type IconName } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import { AccountsButton } from "./Status";
import { openSettings } from "../lib/settingsNav";
import { formatShortcut, isMac } from "../lib/platform";
import logo from "../assets/omnia-logo.png";
import "./Rail.css";

/** The views the rail lists, in order (the phone's Spaces sheet). */
export const VIEWS: { view: View; name: string; icon: IconName }[] = [
  { view: "inbox", name: "Inbox", icon: "inbox" },
  { view: "archive", name: "Archive", icon: "archive" },
  { view: "reminders", name: "Reminders", icon: "clock" },
  { view: "sendLater", name: "Send later", icon: "send" },
  { view: "requests", name: "Requests", icon: "requests" },
  { view: "lowPriority", name: "Low priority", icon: "lowPriority" },
  { view: "codes", name: "Codes", icon: "codes" },
  { view: "people", name: "People", icon: "people" },
  { view: "hidden", name: "Hidden", icon: "hidden" },
];

/** The name the chat list's header shows: the view's, or the network's for its entry. */
export function viewTitle(view: View, network: string | null): string {
  if (network)
    return NETWORKS[network as keyof typeof NETWORKS]?.name ?? network;
  return VIEWS.find((v) => v.view === view)?.name ?? "Inbox";
}

/**
 * The views to tick for the rail. Hidden isn't offered (double-clicking the list's title opens it), unless it's already
 * on the rail, as on the phone.
 */
function viewTicks(): MenuItem[] {
  return VIEWS.filter((v) => !ALWAYS_SHOWN.includes(v.view) && !(v.view === "hidden" && railViewHidden("hidden"))).map((entry) => {
    const shown = !railViewHidden(entry.view);
    return { kind: "item", label: entry.name, checked: shown, onSelect: () => setRailViewShown(entry.view, !shown) };
  });
}

const labelsItem = (): MenuItem => ({
  kind: "item",
  label: "Show names",
  checked: railLabels(),
  onSelect: () => setRailLabels(!railLabels()),
});

/** Right-click on the rail: tick the views it shows, and whether it names them. */
function openViewsMenu(e: MouseEvent) {
  e.preventDefault();
  openContextMenu({
    x: e.clientX,
    y: e.clientY,
    items: [{ kind: "caption", label: "Show in the side bar" }, ...viewTicks(), { kind: "separator" }, labelsItem()],
  });
}

/** What the More button lists: the views that aren't on the rail, then the rail's own settings. */
export function moreItems(): MenuItem[] {
  const rest = VIEWS.filter((v) => railViewHidden(v.view) && v.view !== "hidden");
  return [
    ...rest.map((v): MenuItem => ({ kind: "item", label: v.name, icon: v.icon, onSelect: () => selectView(v.view) })),
    ...(rest.length > 0 ? [{ kind: "separator" } as const] : []),
    { kind: "submenu", label: "Show in the side bar", items: viewTicks() },
    labelsItem(),
  ];
}

function openMore(e: MouseEvent) {
  const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
  openContextMenu({ x: box.right + 6, y: box.top, items: moreItems() });
}

const VIEW_BY_ID = new Map(VIEWS.map((entry) => [entry.view, entry]));

/**
 * Beeper's narrow column of views at the window's left: the views the user picked (right-click to choose, drag to
 * reorder; synced via `bottom_bar`), More for the others, then a filtered inbox per network. A view taken off the rail stays shown while
 * it's the current one. Accounts and Settings sit at its bottom.
 */
export function Rail() {
  const current = () => session.selection();
  const plainView = (view: View) =>
    current().view === view && current().network === null;
  const views = () => {
    const visible = railVisibleViews();
    const sel = current();
    const ordered =
      sel.network === null && !visible.includes(sel.view)
        ? [...visible, sel.view]
        : visible;
    return ordered
      .map((view) => VIEW_BY_ID.get(view))
      .filter((entry): entry is (typeof VIEWS)[number] => entry !== undefined);
  };
  let draggedView: View | null = null;
  return (
    <nav class="rail" aria-label="Views" onContextMenu={openViewsMenu}>
      {/* macOS: the strip under the traffic lights moves the window (hidden elsewhere, `Rail.css`). */}
      <div class="rail-drag" data-tauri-drag-region={isMac() ? "" : undefined} />
      <img class="rail-logo" src={logo} alt="omnia" title="omnia" draggable={false} />
      <div class="rail-scroll">
        <For each={views()}>
          {(entry) => (
            <button
              class="rail-item"
              classList={{ selected: plainView(entry.view) }}
              title={entry.name}
              aria-label={entry.name}
              aria-current={plainView(entry.view) ? "page" : undefined}
              draggable={true}
              onDragStart={(e) => {
                draggedView = entry.view;
                e.dataTransfer?.setData("text/plain", entry.view);
              }}
              onDragOver={(e) => {
                if (draggedView && draggedView !== entry.view) e.preventDefault();
              }}
              onDrop={(e) => {
                e.preventDefault();
                if (draggedView && draggedView !== entry.view) {
                  moveRailView(draggedView, entry.view);
                }
                draggedView = null;
              }}
              onDragEnd={() => {
                draggedView = null;
              }}
              onClick={() => selectView(entry.view)}
            >
              <Icon name={entry.icon} />
              <span class="rail-label">{entry.name}</span>
              <Show when={entry.view === "inbox" && session.unreadTotal() > 0}>
                <span class="rail-badge">
                  {session.unreadTotal() > 99 ? "99+" : session.unreadTotal()}
                </span>
              </Show>
            </button>
          )}
        </For>
        <button class="rail-item" title="More" aria-label="More" aria-haspopup="menu" onClick={openMore}>
          <Icon name="spaces" />
          <span class="rail-label">More</span>
        </button>
        <Show when={session.networks().length > 0}>
          <div class="rail-divider" />
          <For each={session.networks()}>
            {(network) => (
              <button
                class="rail-item"
                classList={{ selected: current().network === network }}
                title={NETWORKS[network].name}
                aria-label={NETWORKS[network].name}
                aria-current={
                  current().network === network ? "page" : undefined
                }
                onClick={() => selectView("inbox", network)}
              >
                <NetworkBadge network={network} size={26} outline={false} />
                <span class="rail-label">{NETWORKS[network].name}</span>
              </button>
            )}
          </For>
        </Show>
      </div>
      <div class="rail-bottom">
        <AccountsButton />
        <button
          class="rail-item"
          title={`Settings (${formatShortcut("Ctrl+,")})`}
          aria-label="Settings"
          onClick={() => openSettings()}
        >
          <Icon name="settings" />
          <span class="rail-label">Settings</span>
        </button>
      </div>
    </nav>
  );
}

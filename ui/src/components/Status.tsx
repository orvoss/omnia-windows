import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import { core, errorText, type BridgeAccount, type Network, type NetworkHealth, type ServerStatus } from "../lib/core";
import { LEVELS, bellIcon, bellLabel, levelOf, type NotifyLevel } from "../lib/notificationSettings";
import { logIn, logOutAccount, openBridgeChat, refreshLoginNetworks } from "../lib/networkLogin";
import { showError } from "../lib/overlays";
import { listTime } from "../lib/format";
import { NETWORKS } from "../lib/networks";
import {
  HEALTH_TEXT,
  alertText,
  linkHealth,
  linkStateText,
  overallHealth,
  serverHealth,
  serverText,
  staleAt,
  stateText,
  statusAlert,
} from "../lib/status";
import { dismissAlert, session } from "../lib/session";
import { Icon } from "./Icon";
import { NetworkBadge } from "./NetworkBadge";
import "./Status.css";

const status = () => session.settings.status as ServerStatus | undefined;

/** A clock that ticks when the status report would go stale, so the dot turns red without a new event. */
function useNow() {
  const [now, setNow] = createSignal(Date.now());
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    clearTimeout(timer);
    const at = staleAt(status());
    const wait = at === null ? null : at - Date.now();
    if (wait !== null && wait > 0) timer = setTimeout(() => setNow(Date.now()), Math.min(wait + 1, 2 ** 31 - 1));
    setNow(Date.now());
  });
  onCleanup(() => clearTimeout(timer));
  return now;
}

const time = (ms: number) => listTime(ms);

/** The Accounts panel, which the health dot and the banner's button open (optionally straight into one network). */
const [panelOpen, setPanelOpen] = createSignal(false);
const [initialNetwork, setInitialNetwork] = createSignal<Network | null>(null);
export const openStatusPanel = (network?: Network) => {
  setInitialNetwork(network ?? null);
  setPanelOpen(true);
};

/**
 * Accounts, at the bottom of the rail: a plug with omnia's health as a dot at its corner (green when it's working, amber
 * when a network is reconnecting or quiet, red when something needs attention, offline counts; grey before any
 * status). Opens the Accounts panel beside the rail.
 */
export function AccountsButton() {
  const now = useNow();
  const health = () => overallHealth(status(), session.sync(), now());
  return (
    <>
      <button
        class="rail-item"
        classList={{ selected: panelOpen() }}
        aria-label={`Accounts: ${HEALTH_TEXT[health()]}`}
        title={`Accounts: ${HEALTH_TEXT[health()]}`}
        aria-expanded={panelOpen()}
        onClick={() => {
          if (panelOpen()) {
            setPanelOpen(false);
          } else {
            openStatusPanel();
          }
        }}
      >
        <Icon name="accounts" />
        <span class={`health-dot rail-health ${health()}`} />
      </button>
      <Show when={panelOpen()}>
        <StatusPanel
          now={now()}
          initialNetwork={initialNetwork()}
          onClose={() => {
            setPanelOpen(false);
            setInitialNetwork(null);
          }}
        />
      </Show>
    </>
  );
}

/** Whether a network counts as logged in: by the status service when it reports one, else by having chats. */
function isConnected(health: NetworkHealth | undefined, chats: number): boolean {
  return health ? ["connected", "reconnecting", "quiet", "phoneNeeded"].includes(health.state) : chats > 0;
}

type AccountsState =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "loaded"; accounts: BridgeAccount[] }
  | { kind: "error"; message: string };

/**
 * The Accounts panel (the phone's Accounts sheet) that the health dot and the banner open: the server's state, then
 * every network with its state or chat count, a bell for its notifications, and Log in / Manage (inline per-network
 * detail view with live per-account controls).
 */
function StatusPanel(props: { now: number; initialNetwork: Network | null; onClose: () => void }) {
  const [counts, setCounts] = createSignal<Partial<Record<Network, number>>>({});
  const [bellFor, setBellFor] = createSignal<Network | null>(null);
  const [managing, setManaging] = createSignal<Network | null>(props.initialNetwork);
  const [accountsState, setAccountsState] = createSignal<AccountsState>({ kind: "idle" });
  const [refreshing, setRefreshing] = createSignal(false);
  let loadSeq = 0;

  core
    .everyChat()
    .then((rows) => {
      const out: Partial<Record<Network, number>> = {};
      for (const row of rows) if (row.network) out[row.network] = (out[row.network] ?? 0) + 1;
      setCounts(out);
    })
    .catch(() => {});

  async function loadAccounts(network: Network) {
    const seq = ++loadSeq;
    setAccountsState({ kind: "loading" });
    try {
      const accounts = await core.networkAccounts(network);
      if (seq !== loadSeq || managing() !== network) return;
      setAccountsState({ kind: "loaded", accounts });
    } catch (e) {
      if (seq !== loadSeq || managing() !== network) return;
      setAccountsState({ kind: "error", message: errorText(e) || "Could not reach bridge" });
    }
  }

  createEffect(() => {
    const net = managing();
    if (net) {
      void loadAccounts(net);
    } else {
      loadSeq++;
      setAccountsState({ kind: "idle" });
    }
  });

  createEffect(() => {
    if (props.initialNetwork) {
      setBellFor(null);
      setManaging(props.initialNetwork);
    }
  });

  async function refresh() {
    if (refreshing()) return;
    setRefreshing(true);
    const current = managing();
    try {
      await Promise.all([
        refreshLoginNetworks().catch(() => [] as string[]),
        current ? loadAccounts(current) : Promise.resolve(),
      ]);
    } finally {
      setRefreshing(false);
    }
  }

  const networks = () =>
    (Object.keys(NETWORKS) as Network[]).map((network) => {
      const health = status()?.networks[network];
      const chats = counts()[network] ?? 0;
      return { network, health, chats, connected: isConnected(health, chats) };
    });

  function onKeyDown(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (bellFor()) setBellFor(null);
    else if (managing()) setManaging(null);
    else props.onClose();
  }
  window.addEventListener("keydown", onKeyDown);
  onCleanup(() => window.removeEventListener("keydown", onKeyDown));

  const chatsText = (n: number) => (n === 1 ? "1 chat" : `${n} chats`);

  async function setLevel(network: Network, level: NotifyLevel) {
    try {
      await core.changeSettings({ type: "setNetworkNotifications", network, level });
    } catch (e) {
      showError(e);
    }
  }

  function startLogin(network: Network) {
    props.onClose();
    void logIn(network);
  }

  function openBot(network: Network) {
    props.onClose();
    void openBridgeChat(network, false);
  }

  const managedEntry = () => {
    const net = managing();
    return net ? networks().find((n) => n.network === net) ?? null : null;
  };

  return (
    <>
      <div class="menu-backdrop" onMouseDown={props.onClose} />
      <div class="status-panel" role="dialog" aria-label="Accounts">
        <Show
          when={bellFor()}
          fallback={
            <Show
              when={managedEntry()}
              fallback={
                <>
                  <div class="status-title">
                    <span class="status-title-text">Accounts</span>
                    <button
                      class="icon-button small"
                      aria-label="Refresh"
                      title="Refresh"
                      disabled={refreshing()}
                      onClick={() => void refresh()}
                    >
                      <Icon name="rewind" size={16} />
                    </button>
                  </div>
                  <div class="status-row">
                    <span class="status-server-icon">
                      <span class={`health-dot ${serverHealth(status(), session.sync(), props.now)}`} />
                    </span>
                    <div class="status-text">
                      <div class="status-name">Server</div>
                      <div class="status-state">{serverText(status(), session.sync(), props.now, time)}</div>
                    </div>
                  </div>
                  <For each={networks()}>
                    {(n) => {
                      const level = () => levelOf(session.settings.network_notifications, n.network);
                      const known = () => !!n.health && n.health.state !== "unknown";
                      // Google Messages' chats stay after a logout, so without the server's status the chat count says
                      // nothing (the phone's rule).
                      const manage = () => n.connected && (n.network !== "gmessages" || known());
                      return (
                        <div class="status-row status-row-clickable" onClick={() => setManaging(n.network)}>
                          <NetworkBadge network={n.network} size={28} outline={false} />
                          <div class="status-text">
                            <div class="status-name">
                              {NETWORKS[n.network].name}
                              <Show when={n.connected && n.health?.account}>
                                <span class="status-account"> · {n.health!.account}</span>
                              </Show>
                            </div>
                            <div
                              class="status-state"
                              classList={{
                                attention: !!n.health && ["needsLogin", "error", "bridgeDown"].includes(n.health.state),
                                quiet: ["quiet", "reconnecting", "phoneNeeded"].includes(n.health?.state ?? ""),
                              }}
                            >
                              <Show when={n.health && linkHealth(n.health.state)}>
                                {(dot) => <span class={`health-dot small ${dot()}`} />}
                              </Show>
                              {[
                                known() ? stateText(n.health!, time) : n.connected ? null : "Not connected",
                                // Proof that messages are getting through, not just that the bridge says it's connected.
                                n.connected && n.health?.lastMessageAt != null && n.health.state !== "quiet"
                                  ? `last message ${time(n.health.lastMessageAt)}`
                                  : null,
                                n.chats > 0 ? chatsText(n.chats) : null,
                                level() !== "all" ? LEVELS.find((l) => l.level === level())!.label : null,
                              ]
                                .filter(Boolean)
                                .join(" · ")}
                            </div>
                          </div>
                          <button
                            class="icon-button small"
                            aria-label={bellLabel(NETWORKS[n.network].name, level())}
                            title={bellLabel(NETWORKS[n.network].name, level())}
                            onClick={(e) => {
                              e.stopPropagation();
                              setBellFor(n.network);
                            }}
                          >
                            <Icon name={bellIcon(level()).icon} filled={bellIcon(level()).filled} size={18} />
                          </button>
                          <button
                            class="button small"
                            classList={{ quiet: manage() }}
                            onClick={(e) => {
                              e.stopPropagation();
                              if (manage()) setManaging(n.network);
                              else startLogin(n.network);
                            }}
                          >
                            {manage() ? "Manage" : "Log in"}
                          </button>
                        </div>
                      );
                    }}
                  </For>
                </>
              }
            >
              {(entry) => {
                const net = () => entry().network;
                const info = () => NETWORKS[net()];
                const health = () => entry().health;
                const known = () => !!health() && health()!.state !== "unknown";
                const meta = () =>
                  [
                    entry().connected && health()?.lastMessageAt != null
                      ? `last message ${time(health()!.lastMessageAt!)}`
                      : null,
                    entry().chats > 0 ? chatsText(entry().chats) : null,
                  ]
                    .filter(Boolean)
                    .join(" · ");

                return (
                  <>
                    <div class="status-title with-back">
                      <button class="icon-button small" aria-label="Back" title="Back" onClick={() => setManaging(null)}>
                        <Icon name="back" size={18} />
                      </button>
                      <NetworkBadge network={net()} size={22} outline={false} />
                      <span class="status-title-text">{info().name}</span>
                      <button
                        class="icon-button small"
                        aria-label="Refresh"
                        title="Refresh"
                        disabled={refreshing() || accountsState().kind === "loading"}
                        onClick={() => void refresh()}
                      >
                        <Icon name="rewind" size={16} />
                      </button>
                    </div>

                    <div class="status-summary-card">
                      <div
                        class="status-summary-state"
                        classList={{
                          attention: !!health() && ["needsLogin", "error", "bridgeDown"].includes(health()!.state),
                          quiet: ["quiet", "reconnecting", "phoneNeeded"].includes(health()?.state ?? ""),
                        }}
                      >
                        <Show when={health() && linkHealth(health()!.state)}>
                          {(dot) => <span class={`health-dot small ${dot()}`} />}
                        </Show>
                        {known()
                          ? stateText(health()!, time)
                          : entry().connected
                            ? "Connected"
                            : "Not connected"}
                      </div>
                      <Show when={meta()}>
                        <div class="status-summary-meta">{meta()}</div>
                      </Show>
                    </div>

                    <div class="status-section-label">Connected Accounts</div>

                    <Show when={accountsState().kind === "loading" || accountsState().kind === "idle"}>
                      <div class="status-accounts-state">Loading accounts…</div>
                    </Show>

                    <Show when={accountsState().kind === "error"}>
                      <div class="status-accounts-error">
                        <div class="status-state attention">
                          Couldn't load accounts: {(accountsState() as { kind: "error"; message: string }).message}
                        </div>
                        <div class="status-detail-actions">
                          <button class="button small quiet" onClick={() => void loadAccounts(net())}>
                            Try again
                          </button>
                          <button class="button small" onClick={() => startLogin(net())}>
                            Log in
                          </button>
                        </div>
                      </div>
                    </Show>

                    <Show when={accountsState().kind === "loaded"}>
                      {(() => {
                        const list = () => (accountsState() as { kind: "loaded"; accounts: BridgeAccount[] }).accounts;
                        return (
                          <Show
                            when={list().length > 0}
                            fallback={
                              <div class="status-accounts-empty">
                                <div class="status-state">No {info().name} accounts connected.</div>
                                <button class="button small status-full-btn" onClick={() => startLogin(net())}>
                                  Log in to {info().name}
                                </button>
                              </div>
                            }
                          >
                            <div class="status-account-list">
                              <For each={list()}>
                                {(account) => {
                                  const needsReconnect = () =>
                                    account.state === "needsLogin" ||
                                    account.state === "error" ||
                                    account.state === "notLoggedIn" ||
                                    account.state === "phoneNeeded";
                                  const summary = () =>
                                    [linkStateText(account.state), account.detail, account.message]
                                      .filter((part): part is string => !!part && part.trim().length > 0)
                                      .join(" · ");
                                  return (
                                    <div class="status-account-row">
                                      <div class="status-text">
                                        <div class="status-name">{account.name}</div>
                                        <div
                                          class="status-state"
                                          classList={{
                                            attention: ["needsLogin", "error", "bridgeDown"].includes(account.state),
                                            quiet: ["quiet", "reconnecting", "phoneNeeded"].includes(account.state),
                                          }}
                                        >
                                          <Show when={linkHealth(account.state)}>
                                            {(dot) => <span class={`health-dot small ${dot()}`} />}
                                          </Show>
                                          {summary()}
                                        </div>
                                      </div>
                                      <div class="status-account-actions">
                                        <Show when={needsReconnect()}>
                                          <button class="button small" onClick={() => startLogin(net())}>
                                            Reconnect
                                          </button>
                                        </Show>
                                        <button
                                          class="button small quiet danger"
                                          onClick={() =>
                                            logOutAccount(net(), account.id, account.name, () => {
                                              if (managing() === net()) void loadAccounts(net());
                                            })
                                          }
                                        >
                                          Log out
                                        </button>
                                      </div>
                                    </div>
                                  );
                                }}
                              </For>
                            </div>
                            <button class="button small quiet status-full-btn" onClick={() => startLogin(net())}>
                              {net() === "discord" ? "Switch account" : "Add another account"}
                            </button>
                          </Show>
                        );
                      })()}
                    </Show>

                    <div class="status-divider" />
                    <div class="status-section-label">Notifications</div>
                    <For each={LEVELS}>
                      {(l) => (
                        <label class="status-row level-row">
                          <input
                            type="radio"
                            name={`network-level-${net()}`}
                            checked={levelOf(session.settings.network_notifications, net()) === l.level}
                            onChange={() => void setLevel(net(), l.level)}
                          />
                          {l.label}
                        </label>
                      )}
                    </For>
                    <p class="status-note">Sounds for each network are in Settings.</p>

                    <div class="status-divider" />
                    <button class="status-bot-link" onClick={() => openBot(net())}>
                      Open bot chat
                    </button>
                  </>
                );
              }}
            </Show>
          }
        >
          {(network) => (
            <>
              <div class="status-title with-back">
                <button class="icon-button small" aria-label="Back" title="Back" onClick={() => setBellFor(null)}>
                  <Icon name="back" size={18} />
                </button>
                {NETWORKS[network()].name} Notifications
              </div>
              <For each={LEVELS}>
                {(l) => (
                  <label class="status-row level-row">
                    <input
                      type="radio"
                      name="network-level"
                      checked={levelOf(session.settings.network_notifications, network()) === l.level}
                      onChange={() => void setLevel(network(), l.level)}
                    />
                    {l.label}
                  </label>
                )}
              </For>
              <p class="status-note">Sounds for each network are in Settings.</p>
            </>
          )}
        </Show>
      </div>
    </>
  );
}

/** Beeper's "Instagram Disconnected" banner over the list, for the first network needing attention not closed. */
export function StatusBanner() {
  const alert = () => statusAlert(status(), session.dismissedAlerts());
  return (
    <Show when={alert()}>
      {(a) => (
        <div class="status-banner" classList={{ quiet: a().health.state === "quiet" || a().health.state === "phoneNeeded" }} role="status">
          <NetworkBadge network={a().network} size={22} outline={false} />
          <span class="status-banner-text">{alertText(a())}</span>
          <button
            class="status-banner-action"
            onClick={() => (a().health.state === "needsLogin" ? void logIn(a().network) : openStatusPanel(a().network))}
          >
            {a().health.state === "needsLogin" ? "Log in" : "Details"}
          </button>
          <button class="icon-button small" aria-label="Close" title="Close" onClick={() => dismissAlert(a().key)}>
            <Icon name="close" size={16} />
          </button>
        </div>
      )}
    </Show>
  );
}

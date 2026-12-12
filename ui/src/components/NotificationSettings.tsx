import { For, Show, createResource } from "solid-js";
import { core, errorText, type DefaultMode, type DesktopSettings, type Network, type Sound } from "../lib/core";
import { DEFAULT_MODES, LEVELS, levelOf, mutedChatSubtitle, soundOptions, soundRows, type NotifyLevel } from "../lib/notificationSettings";
import { session } from "../lib/session";
import { NetworkBadge } from "./NetworkBadge";
import { Toggle } from "./Toggle";
import { Icon } from "./Icon";

/** Settings → Notifications: shown, their text, each network's level and sound. */
export function NotificationSettings(props: {
  settings: DesktopSettings;
  onToggle: (key: "notifications" | "messagePreviews", on: boolean) => void;
  onSound: (key: string, sound: Sound) => void;
  onError: (message: string | null) => void;
}) {
  async function setLevel(network: Network, level: NotifyLevel) {
    props.onError(null);
    try {
      await core.changeSettings({ type: "setNetworkNotifications", network, level });
    } catch (e) {
      props.onError(errorText(e));
    }
  }

  async function test(network: Network | null) {
    props.onError(null);
    try {
      await core.testNotification(network);
    } catch (e) {
      props.onError(errorText(e));
    }
  }

  // The one-to-one and group defaults and the chats muted by hand: the account's room push rules.
  const [defaults, { refetch, mutate }] = createResource(() => core.notificationDefaults().catch(() => null));

  async function setDefault(oneToOne: boolean, mode: DefaultMode) {
    props.onError(null);
    const before = defaults();
    if (before) mutate({ ...before, [oneToOne ? "oneToOne" : "group"]: mode });
    try {
      await core.setDefaultNotificationMode(oneToOne, mode);
    } catch (e) {
      mutate(before ?? null);
      props.onError(errorText(e));
    }
  }

  async function unmute(room: string) {
    props.onError(null);
    try {
      await core.setMuted([room], false);
      await refetch();
    } catch (e) {
      props.onError(errorText(e));
    }
  }

  const s = () => props.settings;
  const rows = () => soundRows(session.networks(), session.settings.network_notifications, s().sounds);

  return (
    <>
      <section>
        <div class="settings-group">
          <Toggle id="notifications-show" label="Show Notifications" checked={s().notifications} onChange={(on) => props.onToggle("notifications", on)} />
          <Toggle
            id="notifications-previews"
            label="Show the Message in Notifications"
            detail="Off, they only say who wrote."
            checked={s().messagePreviews}
            disabled={!s().notifications}
            onChange={(on) => props.onToggle("messagePreviews", on)}
          />
        </div>
      </section>
      <section>
        <h3 id="setting-notifications-networks">Networks</h3>
        <div class="settings-group settings-networks" role="table" aria-label="Networks">
          <div class="settings-network settings-network-head" role="row">
            <span role="columnheader">Network</span>
            <span role="columnheader">Notify me about</span>
            <span role="columnheader">Sound</span>
            <span role="columnheader">Try</span>
          </div>
          <For each={rows()}>
            {(row) => (
              <div class="settings-network" role="row">
                <span class="settings-network-name">
                  <Show
                    when={row.network}
                    fallback={
                      <span class="settings-network-dot" aria-hidden="true">
                        <Icon name={row.key === "reminders" ? "clock" : "inbox"} size={13} />
                      </span>
                    }
                  >
                    {(n) => <NetworkBadge network={n()} size={20} outline={false} />}
                  </Show>
                  {row.label}
                </span>
                <Show when={row.network} fallback={<span />}>
                  {(n) => (
                    <select
                      class="field"
                      aria-label={`What notifies on ${row.label}`}
                      value={levelOf(session.settings.network_notifications, n())}
                      onChange={(e) => setLevel(n(), e.currentTarget.value as NotifyLevel)}
                    >
                      <For each={LEVELS}>{(l) => <option value={l.level}>{l.label}</option>}</For>
                    </select>
                  )}
                </Show>
                <select
                  class="field"
                  aria-label={`Sound for ${row.label}`}
                  value={s().sounds[row.key] ?? "default"}
                  onChange={(e) => props.onSound(row.key, e.currentTarget.value as Sound)}
                >
                  <For each={soundOptions()}>{(o) => <option value={o.sound}>{o.label}</option>}</For>
                </select>
                <Show when={row.key !== "reminders"} fallback={<span />}>
                  <button
                    class="icon-button settings-try"
                    aria-label={`Try ${row.label}'s notification`}
                    title="Show a notification with this sound"
                    disabled={!s().notifications}
                    onClick={() => test(row.network)}
                  >
                    <Icon name="play" size={16} />
                  </button>
                </Show>
              </div>
            )}
          </For>
        </div>
        <p class="settings-note">What notifies on each network is synced with your phone. Sounds are for this computer only.</p>
      </section>
      <Show when={s().notifications && defaults()}>
        {(d) => (
          <>
            <section>
              <h3>Chats</h3>
              <div class="settings-group">
                <label class="settings-switch" id="setting-notifications-direct">
                  <span class="settings-switch-text">
                    One-to-One Chats
                    <small>What a chat notifies for until you change it.</small>
                  </span>
                  <select class="field settings-select" value={d().oneToOne} onChange={(e) => setDefault(true, e.currentTarget.value as DefaultMode)}>
                    <For each={DEFAULT_MODES}>{(m) => <option value={m.mode}>{m.label}</option>}</For>
                  </select>
                </label>
                <label class="settings-switch" id="setting-notifications-groups">
                  <span class="settings-switch-text">
                    Group Chats
                    <small>The same, for groups.</small>
                  </span>
                  <select class="field settings-select" value={d().group} onChange={(e) => setDefault(false, e.currentTarget.value as DefaultMode)}>
                    <For each={DEFAULT_MODES}>{(m) => <option value={m.mode}>{m.label}</option>}</For>
                  </select>
                </label>
              </div>
            </section>
            <Show when={d().muted.length > 0}>
              <section>
                <h3 id="setting-notifications-muted">Muted Chats</h3>
                <div class="settings-group">
                  <For each={d().muted}>
                    {(chat) => (
                      <div class="settings-ad">
                        <span class="settings-switch-text">
                          <span class="settings-ad-text">{chat.name}</span>
                          <small>{mutedChatSubtitle(chat.roomId, session.settings.muted_until)}</small>
                        </span>
                        <button class="button secondary" onClick={() => unmute(chat.roomId)}>
                          Unmute
                        </button>
                      </div>
                    )}
                  </For>
                </div>
              </section>
            </Show>
          </>
        )}
      </Show>
    </>
  );
}

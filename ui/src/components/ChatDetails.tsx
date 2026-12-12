import { For, Show, createResource, createSignal } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, errorText, type ChatRow, type NotificationMode, type RoomDetails } from "../lib/core";
import { NOTIFICATION_LABELS, NOTIFICATION_MODES, memberCountText, sharedMedia } from "../lib/details";
import { chatRooms, hasCustomName, isBridged, isHidden, leaveText, openChatSearch, openInApps, subtitleOf } from "../lib/chatInfo";
import { chatNetworks } from "../lib/merged";
import { NETWORKS } from "../lib/networks";
import { askForName, askToConfirm, attempt, pickPicture, showError, showToast } from "../lib/overlays";
import { pushPane } from "../lib/panes";
import { closeRoom, session } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import { copy } from "./Message";

/** The details pane: the chat's photo, name and topic, its facts, notifications, shortcuts to the other panes, the
 * settings the user's power level allows, and Leave. */
export function ChatDetails(props: { room: ChatRow }) {
  const [details, { refetch }] = createResource(() => props.room.roomId, (id) => core.roomDetails(id));
  const mediaCount = () => sharedMedia(session.timeline, "media").length + sharedMedia(session.timeline, "files").length;

  function setMode(mode: NotificationMode) {
    core.setNotificationMode(props.room.roomId, mode).then(() => refetch(), showError);
  }

  const networks = () => chatNetworks(props.room);
  /** A bridged chat has its own header, actions and omnia options; a plain Matrix room keeps the plain ones. */
  const bridged = () => isBridged(props.room);
  const ids = () => chatRooms(props.room);

  // Where each room of the chat opens in its network's app (a merged chat has several).
  const [apps] = createResource(
    () => (bridged() ? ids() : null),
    async (rooms) => openInApps(await Promise.all(rooms.map((id) => core.roomDetails(id).then((d) => d.openIn, () => null)))),
  );

  function leave() {
    askToConfirm({
      title: bridged() ? "Leave this chat?" : `Leave ${props.room.name}?`,
      text: leaveText(networks()),
      confirm: "Leave",
      danger: true,
      onConfirm: () => core.leave(ids()).then(closeRoom, showError),
    });
  }

  function toggleMute() {
    core.setMuted(ids(), !props.room.muted).then(() => refetch(), showError);
  }

  function rename() {
    askForName({
      title: "Rename in omnia",
      label: "Name",
      initial: props.room.name,
      confirm: "Rename",
      onSubmit: (name) => attempt(core.changeSettings({ type: "setChatName", room: props.room.roomId, name })),
    });
  }

  return (
    <div class="details">
      <div class="details-hero">
        <Avatar id={props.room.id} name={props.room.name} avatar={props.room.avatar} size={72} networks={networks()} />
        <h3 class="details-name selectable">{props.room.name}</h3>
        <Show when={bridged() ? subtitleOf(networks(), details()?.identifier ?? null) : null}>
          {(subtitle) => (
            <Show when={details()?.identifier} fallback={<div class="details-sub">{subtitle()}</div>}>
              {(identifier) => (
                <div class="details-sub copyable" title="Copy the number" onClick={() => copy(identifier())}>
                  {subtitle()}
                </div>
              )}
            </Show>
          )}
        </Show>
        <Show when={details()?.topic}>{(topic) => <p class="details-topic selectable">{topic()}</p>}</Show>
      </div>

      <Show when={bridged()}>
        <div class="details-actions">
          <button class="details-action" onClick={toggleMute}>
            <Icon name={props.room.muted ? "mutedBell" : "bell"} size={20} />
            {props.room.muted ? "Unmute" : "Mute"}
          </button>
          <button class="details-action" onClick={() => openChatSearch(props.room)}>
            <Icon name="search" size={20} />
            Search
          </button>
          <For each={apps()}>
            {(app) => (
              <button class="details-action" onClick={() => attempt(openUrl(app.link))}>
                <Icon name="openWith" size={20} />
                Open in {NETWORKS[app.network].name}
              </button>
            )}
          </For>
        </div>
      </Show>

      <Show when={details.error}>
        <div class="error pane-error">{errorText(details.error)}</div>
      </Show>

      <Show when={details()}>
        {(d) => (
          <>
            <div class="pane-card">
              <button class="pane-row" onClick={() => pushPane({ kind: "members" })}>
                <span>Members</span>
                <span class="pane-row-value">{memberCountText(d().memberCount)}</span>
                <Icon name="chevronRight" size={16} />
              </button>
              {/* omnia's chats aren't encrypted: no "Off" to nag about, only a note when they are. */}
              <Show when={d().encrypted}>
                <div class="pane-row static">
                  <span>Encryption</span>
                  <span class="pane-row-value">On</span>
                </div>
              </Show>
              <label class="pane-row static">
                <span>Notifications</span>
                <select
                  class="pane-select"
                  value={d().notifications}
                  onChange={(e) => setMode(e.currentTarget.value as NotificationMode)}
                >
                  {NOTIFICATION_MODES.map((m) => (
                    <option value={m} selected={m === d().notifications}>
                      {NOTIFICATION_LABELS[m]}
                    </option>
                  ))}
                </select>
              </label>
            </div>

            <div class="pane-card">
              <button class="pane-row" onClick={() => pushPane({ kind: "media" })}>
                <span>Shared media</span>
                <span class="pane-row-value">{mediaCount()}</span>
                <Icon name="chevronRight" size={16} />
              </button>
              <button class="pane-row" onClick={() => pushPane({ kind: "pinned" })}>
                <span>Pinned messages</span>
                <Icon name="chevronRight" size={16} />
              </button>
              <button class="pane-row" onClick={() => pushPane({ kind: "threads" })}>
                <span>Threads</span>
                <Icon name="chevronRight" size={16} />
              </button>
              <button class="pane-row" onClick={() => pushPane({ kind: "polls" })}>
                <span>Polls</span>
                <Icon name="chevronRight" size={16} />
              </button>
            </div>

            <Show when={bridged()}>
              <div class="pane-card">
                <h4 class="pane-heading">omnia</h4>
                <button
                  class="pane-row"
                  onClick={() => attempt(core.changeSettings({ type: "hide", rooms: ids(), hidden: !isHidden(props.room) }))}
                >
                  <span>
                    {isHidden(props.room) ? "Unhide chat" : "Hide chat"}
                    <small class="pane-row-sub">Only shows in the Hidden list</small>
                  </span>
                </button>
                <button class="pane-row" onClick={rename}>
                  <span>
                    Rename in omnia
                    <small class="pane-row-sub">The name only changes here, not on the network</small>
                  </span>
                </button>
                <Show when={hasCustomName(props.room)}>
                  <button
                    class="pane-row"
                    onClick={() => attempt(core.changeSettings({ type: "setChatName", room: props.room.roomId, name: null }))}
                  >
                    <span>Use the original name</span>
                  </button>
                </Show>
              </div>
            </Show>

            <Show when={d().canSetName || d().canSetTopic || d().canSetAvatar}>
              <RoomSettings details={d()} onChanged={() => refetch()} />
            </Show>
          </>
        )}
      </Show>

      <div class="pane-card">
        <button class="pane-row danger" onClick={leave}>
          Leave chat
        </button>
      </div>
    </div>
  );
}

/** Name, topic and photo of the room itself (Matrix's, not omnia's own name and photo for the chat), for whoever's
 * power level allows each. */
function RoomSettings(props: { details: RoomDetails; onChanged: () => void }) {
  const [name, setName] = createSignal(props.details.roomName ?? "");
  const [topic, setTopic] = createSignal(props.details.topic ?? "");
  const [busy, setBusy] = createSignal(false);
  const roomId = () => props.details.roomId;

  async function run(job: Promise<unknown>, done: string) {
    setBusy(true);
    try {
      await job;
      showToast(done);
      props.onChanged();
    } catch (e) {
      showError(e);
    } finally {
      setBusy(false);
    }
  }

  async function changePhoto() {
    const bytes = await pickPicture();
    if (!bytes) return;
    await run(core.uploadPicture(bytes).then((mxc) => core.setRoomAvatar(roomId(), mxc)), "Photo changed");
  }

  return (
    <div class="pane-card settings">
      <h4 class="pane-heading">Room settings</h4>
      <Show when={props.details.canSetAvatar}>
        <div class="settings-line">
          <button class="button quiet" disabled={busy()} onClick={changePhoto}>
            Change photo
          </button>
          <Show when={props.details.avatar}>
            <button class="button quiet" disabled={busy()} onClick={() => run(core.setRoomAvatar(roomId(), null), "Photo removed")}>
              Remove
            </button>
          </Show>
        </div>
      </Show>
      <Show when={props.details.canSetName}>
        <form
          class="settings-line"
          onSubmit={(e) => {
            e.preventDefault();
            run(core.setRoomName(roomId(), name()), "Name changed");
          }}
        >
          <input class="field" placeholder="Room name" value={name()} onInput={(e) => setName(e.currentTarget.value)} />
          <button class="button" disabled={busy() || name().trim() === (props.details.roomName ?? "")}>
            Save
          </button>
        </form>
      </Show>
      <Show when={props.details.canSetTopic}>
        <form
          class="settings-line"
          onSubmit={(e) => {
            e.preventDefault();
            run(core.setRoomTopic(roomId(), topic()), "Topic changed");
          }}
        >
          <textarea class="field" rows="3" placeholder="Topic" value={topic()} onInput={(e) => setTopic(e.currentTarget.value)} />
          <button class="button" disabled={busy() || topic().trim() === (props.details.topic ?? "")}>
            Save
          </button>
        </form>
      </Show>
    </div>
  );
}


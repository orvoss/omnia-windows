import { For, Show, createMemo, createResource, createSignal } from "solid-js";
import { core, errorText, type ChatRow, type MemberInfo } from "../lib/core";
import { roleLabel, searchMembers } from "../lib/details";
import { withoutBridgeBots } from "../lib/chatInfo";
import { askToConfirm, showError, showToast } from "../lib/overlays";
import { pushPane } from "../lib/panes";
import { openRoom, session } from "../lib/session";
import { Avatar } from "./Avatar";
import { copy } from "./Message";
import { Icon } from "./Icon";

/** The chat's people: searchable, with their role, bridge bots last. A click shows their profile. */
export function Members(props: { room: ChatRow }) {
  const [members] = createResource(() => props.room.roomId, (id) => core.chatMembers(id));
  const [query, setQuery] = createSignal("");
  // The bridge bot isn't one of the people in the chat.
  const shown = createMemo(() => searchMembers(withoutBridgeBots(members() ?? []), query()));

  return (
    <div class="members">
      <div class="pane-search">
        <Icon name="search" size={16} />
        <input
          class="pane-search-input"
          placeholder="Search members"
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          aria-label="Search members"
        />
      </div>
      <Show when={members.error}>
        <div class="error pane-error">{errorText(members.error)}</div>
      </Show>
      <Show when={members.loading}>
        <div class="pane-note">Loading…</div>
      </Show>
      <Show when={!members.loading && shown().length === 0 && !members.error}>
        <div class="pane-note">{query().trim() ? "Nobody matches." : "No members."}</div>
      </Show>
      <For each={shown()}>
        {(m) => (
          <button class="member" classList={{ bot: m.bridgeBot }} onClick={() => pushPane({ kind: "profile", member: m })}>
            <Avatar id={m.userId} name={m.name} avatar={m.avatar} size={36} />
            <span class="member-name">{m.name}</span>
            <Show when={roleLabel(m)}>{(role) => <span class="member-role">{role()}</span>}</Show>
          </button>
        )}
      </For>
    </div>
  );
}

/** One person: their user id (to copy) and a button to message them. */
export function MemberProfile(props: { member: MemberInfo }) {
  const [busy, setBusy] = createSignal(false);

  async function message() {
    setBusy(true);
    try {
      const roomId = await core.startDm(props.member.userId);
      await openRoom(roomId);
    } catch (e) {
      showError(e);
    } finally {
      setBusy(false);
    }
  }

  function block() {
    askToConfirm({
      title: `Block ${props.member.name}?`,
      text: "Their messages and invites won't show, on any of your devices. Unblock them in Settings.",
      confirm: "Block",
      danger: true,
      onConfirm: () => core.setBlocked(props.member.userId, true).then(() => showToast(`${props.member.name} is blocked`), showError),
    });
  }

  return (
    <div class="details">
      <div class="details-hero">
        <Avatar id={props.member.userId} name={props.member.name} avatar={props.member.avatar} size={96} />
        <h3 class="details-name selectable">{props.member.name}</h3>
        <Show when={roleLabel(props.member)}>{(role) => <div class="details-sub">{role()}</div>}</Show>
      </div>
      <div class="pane-card">
        <div class="pane-row static">
          <span class="pane-row-value selectable user-id">{props.member.userId}</span>
          <button class="button quiet" onClick={() => copy(props.member.userId)}>
            Copy
          </button>
        </div>
      </div>
      <Show when={!props.member.bridgeBot && props.member.userId !== session.userId()}>
        <div class="pane-actions">
          <button class="button" disabled={busy()} onClick={message}>
            Message
          </button>
          <button class="button quiet danger-text" disabled={busy()} onClick={block}>
            Block
          </button>
        </div>
      </Show>
    </div>
  );
}

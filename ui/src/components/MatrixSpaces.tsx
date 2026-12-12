import { onEscape } from "../lib/overlays";
import { For, Match, Show, Switch, createResource, createSignal } from "solid-js";
import { core, errorText, type SpaceChild } from "../lib/core";
import { openRoom } from "../lib/session";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";

type Opened = { roomId: string; name: string };

/**
 * Matrix spaces, which omnia keeps out of the chat list (the phone's "Matrix spaces" sheet): the user's spaces, a
 * space's rooms and subspaces (open one you're in, join the others), and New space.
 */
export function MatrixSpaces(props: { onClose: () => void }) {
  // The spaces opened, innermost last (back goes up one).
  const [path, setPath] = createSignal<Opened[]>([]);
  const [creating, setCreating] = createSignal(false);
  const [spaces, { refetch: refetchSpaces }] = createResource(() => core.spaces());
  const current = () => path().at(-1) ?? null;
  const [children, { refetch: refetchChildren }] = createResource(current, (s) => core.spaceChildren(s.roomId));
  const [busy, setBusy] = createSignal<string | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [name, setName] = createSignal("");
  const [topic, setTopic] = createSignal("");

  async function open(child: SpaceChild) {
    if (child.isSpace && child.joined) {
      setPath([...path(), { roomId: child.roomId, name: child.name }]);
      return;
    }
    setBusy(child.roomId);
    setError(null);
    try {
      if (!child.joined) await core.join(child.roomId);
      if (child.isSpace) {
        setPath([...path(), { roomId: child.roomId, name: child.name }]);
        refetchSpaces();
      } else {
        props.onClose();
        await openRoom(child.roomId);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  async function create() {
    setBusy("new");
    setError(null);
    try {
      const spaceName = name().trim();
      const id = await core.createSpace(spaceName, topic());
      setCreating(false);
      setName("");
      setTopic("");
      await refetchSpaces();
      setPath([{ roomId: id, name: spaceName }]);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(null);
    }
  }

  const title = () => (creating() ? "New space" : (current()?.name ?? "Matrix spaces"));

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <form
        class="dialog picker spaces-dialog"
        role="dialog"
        aria-label={title()}
        onKeyDown={onEscape(props.onClose)}
        onSubmit={(e) => {
          e.preventDefault();
          if (creating() && name().trim()) create();
        }}
      >
        <header class="spaces-header">
          <Show when={path().length > 0 || creating()}>
            <button
              type="button"
              class="icon-button"
              aria-label="Back"
              title="Back"
              onClick={() => (creating() ? setCreating(false) : setPath(path().slice(0, -1)))}
            >
              <Icon name="back" size={20} />
            </button>
          </Show>
          <h2>{title()}</h2>
        </header>
        <Switch>
          <Match when={creating()}>
            <input class="field" placeholder="Space name" aria-label="Space name" value={name()} onInput={(e) => setName(e.currentTarget.value)} autofocus />
            <input class="field" placeholder="Topic (optional)" aria-label="Topic" value={topic()} onInput={(e) => setTopic(e.currentTarget.value)} />
          </Match>
          <Match when={current()}>
            <div class="picker-list">
              <Show when={children.loading}>
                <p>Loading…</p>
              </Show>
              <Show when={children.error}>
                <p class="error">{errorText(children.error)}</p>
              </Show>
              <Show when={children() && children()!.length === 0}>
                <p>Nothing in this space yet.</p>
              </Show>
              <For each={children()}>
                {(child) => (
                  <div class="picker-row static">
                    <Avatar id={child.roomId} name={child.name} avatar={child.avatar} size={32} />
                    <span class="picker-name">
                      {child.name}
                      <small class="picker-sub">
                        {child.isSpace ? "Space · " : ""}
                        {child.members === 1 ? "1 member" : `${child.members} members`}
                        {child.topic ? ` · ${child.topic}` : ""}
                      </small>
                    </span>
                    <button type="button" class="button quiet" disabled={busy() !== null} onClick={() => open(child).then(() => !child.joined && refetchChildren())}>
                      {busy() === child.roomId ? "Joining…" : child.joined ? "Open" : "Join"}
                    </button>
                  </div>
                )}
              </For>
            </div>
          </Match>
          <Match when={true}>
            <div class="picker-list">
              <Show when={spaces() && spaces()!.length === 0}>
                <p>You're not in any Matrix spaces. Spaces group Matrix rooms; omnia's chats don't need them.</p>
              </Show>
              <For each={spaces()}>
                {(space) => (
                  <button type="button" class="picker-row" onClick={() => setPath([{ roomId: space.roomId, name: space.name }])}>
                    <Avatar id={space.roomId} name={space.name} avatar={space.avatar} size={32} />
                    <span class="picker-name">{space.name}</span>
                    <Icon name="chevronRight" size={16} />
                  </button>
                )}
              </For>
            </div>
          </Match>
        </Switch>
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="dialog-buttons">
          <Show when={!creating() && !current()}>
            <button type="button" class="button quiet new-chat-room" onClick={() => setCreating(true)}>
              <Icon name="plus" size={16} /> New space
            </button>
          </Show>
          <button type="button" class="button quiet" onClick={props.onClose}>
            Close
          </button>
          <Show when={creating()}>
            <button class="button" type="submit" disabled={busy() !== null || !name().trim()}>
              Create
            </button>
          </Show>
        </div>
      </form>
    </div>
  );
}

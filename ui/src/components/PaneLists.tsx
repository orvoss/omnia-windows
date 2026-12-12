import { For, Show, createMemo, createResource, createSignal } from "solid-js";
import { core, errorText, type ChatRow, type EventEntry } from "../lib/core";
import { clock, listTime } from "../lib/format";
import { pollsOf, sharedMedia } from "../lib/details";
import { fileSize } from "../lib/messages";
import { jumpToMessage } from "../lib/jump";
import { fileUrl } from "../lib/media";
import { openThreadPane } from "../lib/panes";
import { pinnedMessages, refreshPins } from "../lib/pinned";
import { showError } from "../lib/overlays";
import { session, setViewing } from "../lib/session";
import { nsfwMode } from "../lib/nsfw";
import { Icon } from "./Icon";
import { saveFile } from "./MessageContent";

/** The chat's pinned messages (a merged chat's from all its rooms): a click jumps to the message; the pin icon unpins it. */
export function PinnedPane(props: { room: ChatRow }) {
  return (
    <div class="pane-list">
      <Show when={pinnedMessages().length === 0}>
        <div class="pane-note">Nothing is pinned. Pin a message from its menu to keep it handy.</div>
      </Show>
      <For each={[...pinnedMessages()].reverse()}>
        {(pin) => (
          <div class="pane-item">
            <button class="pane-item-main" onClick={() => jumpToMessage(pin.eventId)}>
              <span class="pane-item-title">
                {pin.senderName} <span class="pane-item-time">{listTime(pin.timestamp)}</span>
              </span>
              <span class="pane-item-text">{pin.text}</span>
            </button>
            {/* The server refuses it, with a sentence, if the user's power level doesn't allow it. */}
              <button
                class="icon-button"
                aria-label="Unpin"
                title="Unpin"
                onClick={() => core.pinEvent(pin.roomId, pin.eventId, false).then(() => refreshPins(props.room.roomId), showError)}
              >
                <Icon name="close" size={16} />
              </button>
          </div>
        )}
      </For>
    </div>
  );
}

/** The chat's threads (a merged chat's from all its rooms), most recently active first. A click opens the thread. */
export function ThreadsPane(props: { room: ChatRow }) {
  const [threads] = createResource(() => props.room.roomId, (id) => core.roomThreads(id));
  return (
    <div class="pane-list">
      <Show when={threads.error}>
        <div class="error pane-error">{errorText(threads.error)}</div>
      </Show>
      <Show when={threads.loading}>
        <div class="pane-note">Loading…</div>
      </Show>
      <Show when={threads() && threads()!.length === 0}>
        <div class="pane-note">No threads yet. Choose "Reply in thread" on a message to start one.</div>
      </Show>
      <For each={threads()}>
        {(t) => (
          <button class="pane-item thread-item" onClick={() => openThreadPane(t.rootEventId, t.roomId)}>
            <span class="pane-item-title">
              {t.senderName} <span class="pane-item-time">{listTime(t.timestamp)}</span>
            </span>
            <span class="pane-item-text">{t.text}</span>
            <span class="pane-item-sub">
              {t.replies} {t.replies === 1 ? "reply" : "replies"}
              <Show when={t.latest}>{(l) => ` · ${l().senderName}: ${l().text}`}</Show>
            </span>
          </button>
        )}
      </For>
    </div>
  );
}

/** The loaded timeline's polls, running ones first. A click jumps to the poll. */
export function PollsPane() {
  const polls = createMemo(() => pollsOf(session.timeline));
  return (
    <div class="pane-list">
      <Show when={polls().length === 0}>
        <div class="pane-note">No polls in the messages loaded so far.</div>
      </Show>
      <For each={polls()}>
        {(p) => {
          const poll = () => (p.content.type === "poll" ? p.content : null);
          return (
            <button class="pane-item thread-item" onClick={() => p.eventId && jumpToMessage(p.eventId)}>
              <span class="pane-item-title">
                {poll()?.question} <span class="pane-item-time">{poll()?.ended ? "Ended" : "Running"}</span>
              </span>
              <span class="pane-item-sub">
                {p.senderName} · {clock(p.timestamp)} · {poll()?.totalVotes ?? 0} {poll()?.totalVotes === 1 ? "vote" : "votes"}
              </span>
            </button>
          );
        }}
      </For>
    </div>
  );
}

/** The loaded timeline's photos and videos (a grid that opens the viewer) and files (a click saves). */
export function MediaPane() {
  const [tab, setTab] = createSignal<"media" | "files">("media");
  const items = createMemo(() => sharedMedia(session.timeline, tab()));
  return (
    <div class="pane-list">
      <div class="pane-tabs" role="tablist">
        <button role="tab" aria-selected={tab() === "media"} classList={{ on: tab() === "media" }} onClick={() => setTab("media")}>
          Photos and videos
        </button>
        <button role="tab" aria-selected={tab() === "files"} classList={{ on: tab() === "files" }} onClick={() => setTab("files")}>
          Files
        </button>
      </div>
      <Show when={items().length === 0}>
        <div class="pane-note">Nothing here in the messages loaded so far.</div>
      </Show>
      <Show when={tab() === "media"}>
        <div class="media-grid">
          <For each={items()}>{(e) => <MediaTile entry={e} />}</For>
        </div>
      </Show>
      <Show when={tab() === "files"}>
        <For each={items()}>
          {(e) => {
            const file = () => (e.content.type === "file" || e.content.type === "audio" ? e.content : null);
            return (
              <button class="pane-item thread-item" onClick={() => file() && saveFile(file()!.media, file()!.filename)}>
                <span class="pane-item-title">{file()?.filename}</span>
                <span class="pane-item-sub">
                  {fileSize(file()?.media.size)} · {e.senderName} · {listTime(e.timestamp)}
                </span>
              </button>
            );
          }}
        </For>
      </Show>
    </div>
  );
}

function MediaTile(props: { entry: EventEntry }) {
  const c = () => props.entry.content;
  const src = () => {
    const content = c();
    if (content.type === "image") return fileUrl(content.thumbnail ?? content.media, 110);
    if (content.type === "video") return fileUrl(content.thumbnail, 110);
    return null;
  };
  return (
    <button class="media-tile" classList={{ blurred: nsfwMode() }} onClick={() => setViewing(props.entry.id)} aria-label="Open">
      <Show when={src()} fallback={<span class="picture-missing">{c().type === "video" ? "Video" : "Photo"}</span>}>
        {(url) => <img src={url()} alt="" loading="lazy" draggable={false} />}
      </Show>
      <Show when={c().type === "video"}>
        <span class="play-mark small">
          <Icon name="play" size={14} />
        </span>
      </Show>
    </button>
  );
}

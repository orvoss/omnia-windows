import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup } from "solid-js";
import type { ChatRow, EventEntry } from "../lib/core";
import { core } from "../lib/core";
import { dayLabel } from "../lib/format";
import { position } from "../lib/groups";
import { showError } from "../lib/overlays";
import { closeThread, loadMore, openThread, thread } from "../lib/thread";
import { Message } from "./Message";

/** How many pages of older messages a newly opened thread loads before waiting for scrolling (threads are short). */
const FIRST_PAGES = 5;

/** One thread: its root and replies (the same Message as the chat's), and a composer that sends into the thread. */
export function ThreadPane(props: { room: ChatRow; rootEventId: string; /** The room the thread is in (a merged chat's other room). */ threadRoomId?: string }) {
  const threadRoomId = () => props.threadRoomId ?? props.room.roomId;
  createEffect(
    on(
      () => [props.rootEventId, threadRoomId()] as const,
      ([root, roomId]) => {
        openThread(roomId, root).catch(showError);
      },
    ),
  );
  onCleanup(closeThread);

  // The thread's start is loaded as soon as its timeline is open.
  createEffect(
    on(thread.generation, async (gen) => {
      for (let i = 0; gen !== null && i < FIRST_PAGES && !thread.atStart() && thread.generation() === gen; i++) {
        try {
          await loadMore();
        } catch {
          break;
        }
      }
    }),
  );

  return (
    <div class="thread-pane">
      <div class="timeline-scroller" onScroll={(e) => {
        const el = e.currentTarget;
        if (el.scrollHeight - el.clientHeight + el.scrollTop < 300) loadMore().catch(() => {});
      }}>
        <div class="timeline-items selectable">
          <For each={thread.entries}>
            {(entry, i) => (
              <Switch>
                <Match when={entry.kind === "dayDivider" && entry}>
                  {(d) => <div class="day-divider">{dayLabel(d().timestamp)}</div>}
                </Match>
                <Match when={entry.kind === "event" && entry.content.type === "info" && entry}>
                  {(e) => <div class="info-line">{(e() as EventEntry).summary}</div>}
                </Match>
                <Match when={entry.kind === "event" && entry}>
                  {(e) => (
                    <Message
                      entry={e()}
                      first={position(thread.entries, i()).first}
                      last={position(thread.entries, i()).last}
                      showName={!props.room.isDm}
                      roomId={threadRoomId()}
                      focused={false}
                      onJump={() => {}}
                      generation={thread.generation()}
                      inThreadPane
                    />
                  )}
                </Match>
              </Switch>
            )}
          </For>
          <Show when={thread.entries.length === 0}>
            <div class="timeline-note">Loading…</div>
          </Show>
        </div>
      </div>
      <ThreadComposer />
    </div>
  );
}

/** A plain composer for the thread: Enter sends, Shift+Enter starts a new line. Attachments and the rest come with
 * the chat's composer later. */
function ThreadComposer() {
  let input!: HTMLTextAreaElement;
  const [text, setText] = createSignal("");

  function send() {
    const gen = thread.generation();
    const body = text().trim();
    if (gen === null || !body) return;
    setText("");
    core.sendText(gen, body, null).catch((e) => {
      setText(body);
      showError(e);
    });
  }

  return (
    <form
      class="thread-composer"
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <textarea
        ref={input}
        class="field"
        rows="1"
        placeholder="Reply in thread"
        value={text()}
        onInput={(e) => setText(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
            e.preventDefault();
            send();
          }
        }}
      />
      <button class="button" disabled={!text().trim() || thread.generation() === null}>
        Send
      </button>
    </form>
  );
}

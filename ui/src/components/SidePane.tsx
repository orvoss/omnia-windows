import { Match, Show, Switch, createEffect, on, onCleanup } from "solid-js";
import type { ChatRow } from "../lib/core";
import { canGoBack, closePane, goBack, pane } from "../lib/panes";
import { escapeTarget, overlayOpen } from "../lib/overlays";
import { isSelecting } from "../lib/chatSelection";
import { search } from "../lib/search";
import { session } from "../lib/session";
import { closeContact } from "../lib/people";
import { ChatDetails } from "./ChatDetails";
import { ContactCard } from "./ContactCard";
import { Icon } from "./Icon";
import { MediaPane, PinnedPane, PollsPane, ThreadsPane } from "./PaneLists";
import { MemberProfile, Members } from "./Members";
import { ThreadPane } from "./ThreadPane";
import { CommentsPane } from "./CommentsPane";
import { ChatSearch } from "./ChatSearch";
import "./SidePane.css";

const TITLES = {
  details: "Chat details",
  contact: "Contact",
  members: "Members",
  profile: "Member",
  pinned: "Pinned messages",
  threads: "Threads",
  polls: "Polls",
  media: "Shared media",
  search: "Search",
  thread: "Thread",
  comments: "Comments",
} as const;

/**
 * The third pane, on the right of the chat: details, members, pinned messages, threads, polls, shared media, one
 * thread or a Telegram post's comments. Esc or the X closes it; under ~1000 px it covers the timeline instead of sitting beside it.
 */
export function SidePane(props: { room: ChatRow | null }) {
  // Another chat has other details.
  // The contact card stays while People is the view: clicking another person opens their chat and updates the card.
  createEffect(
    on(
      () => session.openRoomId(),
      () => {
        if (pane()?.kind === "contact" && session.selection().view === "people") return;
        closePane();
      },
      { defer: true },
    ),
  );
  // ...and it goes when People does.
  createEffect(on(() => session.selection().view, () => pane()?.kind === "contact" && closeContact(), { defer: true }));

  function onKeyDown(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    // One layer a press: a menu, dialog, picker or viewer has Esc first, then selecting chats (the Inbox's).
    const target = escapeTarget({ overlay: overlayOpen({ viewer: !!session.viewing(), search: search.open() }), selecting: isSelecting(), pane: !!pane() });
    if (target !== "pane") return;
    e.preventDefault();
    closePane();
  }
  window.addEventListener("keydown", onKeyDown);
  onCleanup(() => window.removeEventListener("keydown", onKeyDown));

  return (
    <Show when={pane()} keyed>
      {(current) => (
        <aside class="side-pane" aria-label={TITLES[current.kind]}>
          <header class="side-header">
            <Show when={canGoBack()}>
              <button class="icon-button" aria-label="Back" title="Back" onClick={goBack}>
                <Icon name="back" size={20} />
              </button>
            </Show>
            <h2 class="side-title">{TITLES[current.kind]}</h2>
            <button class="icon-button" aria-label="Close" title="Close (Esc)" onClick={closePane}>
              <Icon name="close" size={20} />
            </button>
          </header>
          <Show when={props.room}>
            {(room) => (
              <div class="side-body">
                <Switch>
                  <Match when={current.kind === "details"}>
                    <ChatDetails room={room()} />
                  </Match>
                  <Match when={current.kind === "contact"}>
                    <ContactCard />
                  </Match>
                  <Match when={current.kind === "members"}>
                    <Members room={room()} />
                  </Match>
                  <Match when={current.kind === "profile" && current}>{(p) => <MemberProfile member={(p() as Extract<typeof current, { kind: "profile" }>).member} />}</Match>
                  <Match when={current.kind === "pinned"}>
                    <PinnedPane room={room()} />
                  </Match>
                  <Match when={current.kind === "threads"}>
                    <ThreadsPane room={room()} />
                  </Match>
                  <Match when={current.kind === "polls"}>
                    <PollsPane />
                  </Match>
                  <Match when={current.kind === "search"}>
                    <ChatSearch />
                  </Match>
                  <Match when={current.kind === "media"}>
                    <MediaPane />
                  </Match>
                  <Match when={current.kind === "comments" && current}>
                    {(p) => {
                      const post = () => p() as Extract<typeof current, { kind: "comments" }>;
                      return <CommentsPane roomId={post().roomId} eventId={post().eventId} room={room()} />;
                    }}
                  </Match>
                  <Match when={current.kind === "thread" && current}>
                    {(p) => {
                      const thread = () => p() as Extract<typeof current, { kind: "thread" }>;
                      return <ThreadPane room={room()} rootEventId={thread().rootEventId} threadRoomId={thread().roomId ?? room().roomId} />;
                    }}
                  </Match>
                </Switch>
              </div>
            )}
          </Show>
        </aside>
      )}
    </Show>
  );
}

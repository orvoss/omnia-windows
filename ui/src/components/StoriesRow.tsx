import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { session } from "../lib/session";
import { clearStories, openStories, refreshStories, ringArcs, seenIds, shownPeople, storiesShown, storyPeople, UNSEEN_COLOUR, type ShownPerson } from "../lib/stories";
import { Avatar } from "./Avatar";
import { StoryViewer } from "./StoryViewer";
import { wheelScrollsSideways } from "../lib/sideScroll";
import "./StoriesRow.css";

/** How often the statuses are read again while the row is up (a new one has no other signal: the status room isn't a chat). */
const REFRESH_MS = 2 * 60 * 1000;
const RING = 66;

/**
 * WhatsApp statuses as Stories (omnia-android's `OmniaStoriesRow`): circles above the pinned chats in the WhatsApp view
 * of the inbox, each ringed with an arc per status, green until seen. Nothing when there are none.
 */
export function StoriesRow() {
  const shown = () => storiesShown(session.selection());
  createEffect(() => {
    if (!shown()) return clearStories();
    void refreshStories();
    const timer = setInterval(() => void refreshStories(), REFRESH_MS);
    onCleanup(() => clearInterval(timer));
  });
  const people = createMemo(() => shownPeople(storyPeople(), seenIds()));
  return (
    <Show when={shown() && people().length > 0}>
      <div class="stories" ref={wheelScrollsSideways} role="list" aria-label="Statuses">
        <For each={people()}>{(person, i) => <StoryCircle person={person} onClick={() => openStories(i())} />}</For>
      </div>
      <StoryViewer people={people()} />
    </Show>
  );
}

function StoryCircle(props: { person: ShownPerson; onClick: () => void }) {
  return (
    <button class="story" role="listitem" title={props.person.own ? "My status" : props.person.name} onClick={props.onClick}>
      <span class="story-photo" style={{ width: `${RING}px`, height: `${RING}px` }}>
        <Ring seen={props.person.seen} />
        <Avatar id={props.person.userId} name={props.person.name} avatar={props.person.avatar} size={52} />
      </span>
      <span class="story-name" classList={{ seen: props.person.allSeen }}>
        {props.person.own ? "My status" : props.person.name}
      </span>
    </button>
  );
}

/** WhatsApp's ring: one arc per status, green until seen, with small gaps between them. */
function Ring(props: { seen: boolean[] }) {
  const stroke = 2.5;
  const r = (RING - stroke) / 2;
  const c = RING / 2;
  const point = (deg: number) => [c + r * Math.cos((deg * Math.PI) / 180), c + r * Math.sin((deg * Math.PI) / 180)];
  return (
    <svg class="story-ring" width={RING} height={RING} viewBox={`0 0 ${RING} ${RING}`} aria-hidden="true">
      <For each={ringArcs(props.seen.length)}>
        {(arc, i) => {
          const [x1, y1] = point(arc.start);
          // A single status is a whole circle (an arc can't start and end at one point).
          const [x2, y2] = point(arc.start + Math.min(arc.sweep, 359.9));
          const seen = () => props.seen[i()];
          return (
            <path
              d={`M ${x1} ${y1} A ${r} ${r} 0 ${arc.sweep > 180 ? 1 : 0} 1 ${x2} ${y2}`}
              fill="none"
              stroke={seen() ? "var(--text-secondary)" : UNSEEN_COLOUR}
              stroke-width={seen() ? stroke * 0.7 : stroke}
              stroke-linecap="round"
              opacity={seen() ? 0.6 : 1}
            />
          );
        }}
      </For>
    </svg>
  );
}

import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { fileUrl, streamUrl } from "../lib/media";
import { dayLabel, clock } from "../lib/format";
import { closeStories, firstUnseen, markSeen, nextStep, previousStep, showMs, textBackground, viewing, type ImageContent, type ShownPerson, type Step, type TextContent, type VideoContent } from "../lib/stories";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";
import "./StoryViewer.css";

const TICK_MS = 50;

/**
 * WhatsApp's status viewer (omnia-android's `OmniaStoryViewer`): one person's statuses in turn with a bar for each, then
 * the next person's. Click the right side (or press the right arrow) for the next, the left side (left arrow) for the
 * previous; hold the mouse button (or press space) to pause; Esc closes. Each status shown is marked seen.
 */
export function StoryViewer(props: { people: ShownPerson[] }) {
  return (
    <Show when={viewing()} keyed>
      {(start) => <Viewer people={props.people} start={start} />}
    </Show>
  );
}

function Viewer(props: { people: ShownPerson[]; start: number }) {
  const [personIndex, setPersonIndex] = createSignal(Math.min(props.start, props.people.length - 1));
  // The statuses seen while the viewer is open must not move where it starts: the position is taken once per person.
  const [storyIndex, setStoryIndex] = createSignal(firstUnseen(props.people[personIndex()] ?? { seen: [] }));
  const [held, setHeld] = createSignal(false);
  const [spaced, setSpaced] = createSignal(false);
  const [ready, setReady] = createSignal(false);
  const [progress, setProgress] = createSignal(0);
  let root!: HTMLDivElement;
  let video: HTMLVideoElement | undefined;

  const person = () => props.people[personIndex()];
  const story = () => person()?.stories[storyIndex()];
  const paused = () => held() || spaced();

  function go(step: Step) {
    if (step === "close") return closeStories();
    setPersonIndex(step.person);
    setStoryIndex(step.story);
  }
  const next = () => go(nextStep(props.people, personIndex(), storyIndex()));
  const previous = () => go(previousStep(props.people, personIndex(), storyIndex()));

  // A new status: starts over, and counts as seen.
  createEffect(
    on(
      () => story()?.eventId,
      (id) => {
        setProgress(0);
        setReady(story()?.content.type === "text");
        setSpaced(false);
        if (id) markSeen(id);
      },
    ),
  );

  // Pictures and text fill the bar over their time; a video's bar follows the video.
  const timer = setInterval(() => {
    const s = story();
    if (!s || paused() || !ready() || s.content.type === "video") return;
    const total = showMs(s.content, null);
    const filled = progress() + TICK_MS / total;
    if (filled >= 1) next();
    else setProgress(filled);
  }, TICK_MS);
  onCleanup(() => clearInterval(timer));

  createEffect(() => {
    if (!video) return;
    if (paused()) video.pause();
    else void video.play().catch(() => {});
  });

  function onKey(e: KeyboardEvent) {
    switch (e.key) {
      case "ArrowRight":
        return next();
      case "ArrowLeft":
        return previous();
      case " ":
        e.preventDefault();
        return setSpaced(!spaced());
      case "Escape":
        e.stopPropagation();
        return closeStories();
    }
  }
  onMount(() => root.focus());

  return (
    <Show when={story()}>
      {(s) => (
        <div class="story-viewer" ref={root} tabIndex={-1} role="dialog" aria-label="Status" onKeyDown={onKey}>
          <div class="story-stage" onMouseDown={() => setHeld(true)} onMouseUp={() => setHeld(false)} onMouseLeave={() => setHeld(false)}>
            <Switch>
              <Match when={s().content.type === "image" && s().content}>
                {(c) => (
                  <img
                    class="story-media"
                    src={fileUrl((c() as ImageContent).media) ?? undefined}
                    alt={s().caption ?? ""}
                    onLoad={() => setReady(true)}
                    onError={() => setReady(true)}
                  />
                )}
              </Match>
              <Match when={s().content.type === "video" && s().content}>
                {(c) => {
                  const content = c() as VideoContent;
                  return (
                    <video
                      class="story-media"
                      ref={video}
                      src={streamUrl(content.media) ?? undefined}
                      autoplay
                      playsinline
                      onCanPlay={() => setReady(true)}
                      // A video that can't be played moves on.
                      onError={next}
                      onTimeUpdate={(e) => {
                        const d = e.currentTarget.duration;
                        if (d > 0) setProgress(e.currentTarget.currentTime / d);
                      }}
                      onEnded={next}
                    />
                  );
                }}
              </Match>
              <Match when={s().content.type === "text" && s().content}>
                {(c) => (
                  <div class="story-text" style={{ background: textBackground(s().eventId) }}>
                    <span classList={{ long: (c() as TextContent).text.length >= 80 }}>{(c() as TextContent).text}</span>
                  </div>
                )}
              </Match>
            </Switch>
            <Show when={!ready()}>
              <div class="story-loading" aria-label="Loading">
                …
              </div>
            </Show>
            <button class="story-hit back" aria-label="Previous" tabIndex={-1} onClick={previous} />
            <button class="story-hit forward" aria-label="Next" tabIndex={-1} onClick={next} />
          </div>
          <div class="story-top">
            <div class="story-bars">
              <For each={person().stories}>
                {(_, i) => (
                  <span class="story-bar">
                    <span class="story-bar-fill" style={{ width: `${(i() < storyIndex() ? 1 : i() === storyIndex() ? Math.min(1, progress()) : 0) * 100}%` }} />
                  </span>
                )}
              </For>
            </div>
            <div class="story-who">
              <Avatar id={person().userId} name={person().name} avatar={person().avatar} size={36} />
              <span class="story-who-text">
                <span class="story-who-name">{person().own ? "My status" : person().name}</span>
                <small>
                  {dayLabel(s().timestamp)} · {clock(s().timestamp)}
                </small>
              </span>
              <Show when={paused()}>
                <span class="story-paused">Paused</span>
              </Show>
              <button class="icon-button story-close" aria-label="Close" title="Close" onClick={closeStories}>
                <Icon name="close" size={20} />
              </button>
            </div>
          </div>
          <Show when={s().caption}>
            {(caption) => <div class="story-caption selectable">{caption()}</div>}
          </Show>
        </div>
      )}
    </Show>
  );
}

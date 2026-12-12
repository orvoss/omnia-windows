import { For, Match, Show, Switch, onCleanup, onMount, type JSX } from "solid-js";
import { session } from "../lib/session";
import { openLink } from "../lib/openLink";
import { setShown, shownTranslation } from "../lib/translation";
import { leftoverLabel, linkedTranslation, linksIn } from "../lib/translatedLinks";

/**
 * A message's text, or a file's caption, as translation shows it (the phone's `OmniaTranslatedText` and
 * `OmniaTranslatingText`): its translation marked "✨ Translated", with the original's links kept (linked in the
 * translation where their URL or label survived, else listed under it), or the original pulsing with
 * "✨ Translating…" while it's on its way (on screen, so it goes first). `html` is the original's formatted text.
 */
export function Translatable(props: { text: string | null; html?: string | null; own: boolean; children: JSX.Element }) {
  const shown = () => shownTranslation(session.openRoomId(), props.text, props.own);
  return (
    <Switch fallback={props.children}>
      <Match when={shown() === "pending" && props.text}>{(text) => <Pending text={text()}>{props.children}</Pending>}</Match>
      <Match when={shown() !== null && shown() !== "pending" && (shown() as string)}>
        {(translation) => <Translation text={translation()} original={props.text ?? ""} html={props.html ?? null} />}
      </Match>
    </Switch>
  );
}

function Translation(props: { text: string; original: string; html: string | null }) {
  const linked = () => linkedTranslation(props.text, linksIn(props.html, props.original));
  return (
    <>
      <span class="plain-text translated-text" onClick={openLink}>
        <For each={linked().parts}>{(part) => (part.url ? <a href={part.url}>{part.text}</a> : part.text)}</For>
      </span>
      <Show when={linked().leftover.length}>
        <span class="translated-links">
          <For each={linked().leftover}>
            {(link) => (
              <a class="translated-link" href={link.url} onClick={openLink}>
                🔗 {leftoverLabel(link)}
              </a>
            )}
          </For>
        </span>
      </Show>
      <span class="translation-mark">✨ Translated</span>
    </>
  );
}

function Pending(props: { text: string; children: JSX.Element }) {
  let el!: HTMLSpanElement;
  let visible = false;
  // Read once: the cleanup runs after the <Match> that gave the text has moved on, when reading it again throws.
  const text = props.text;
  onMount(() => {
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting !== visible) {
        visible = entry.isIntersecting;
        setShown(text, visible);
      }
    });
    observer.observe(el);
    onCleanup(() => {
      observer.disconnect();
      if (visible) setShown(text, false);
    });
  });
  return (
    <span ref={el} class="translating">
      <span class="translating-text">{props.children}</span>
      <span class="translation-mark pending">✨ Translating…</span>
    </span>
  );
}

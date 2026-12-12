import { For, Show, createMemo, createSignal, onMount } from "solid-js";
import {
  EMOJI_GROUPS,
  SKIN_TONES,
  TONE_SWATCHES,
  allowedFilter,
  recentEmoji,
  rememberEmoji,
  saveTone,
  savedTone,
  searchEmoji,
  withTone,
  type SkinTone,
} from "../lib/emoji";
import "./EmojiPicker.css";

/**
 * The emoji picker: search by name or keyword, categories, recently used and skin tones. `allowed` limits it to a
 * network's reactions. Used in the reaction dialog and from the composer's smiley button.
 */
export function EmojiPicker(props: { allowed?: string[] | null; onSelect: (emoji: string) => void }) {
  let scroller!: HTMLDivElement;
  let search!: HTMLInputElement;
  const [query, setQuery] = createSignal("");
  const [tone, setTone] = createSignal<SkinTone>(savedTone());
  const [toneOpen, setToneOpen] = createSignal(false);
  const [recent, setRecent] = createSignal(recentEmoji());
  const fits = createMemo(() => allowedFilter(props.allowed ?? null));
  const groups = createMemo(() =>
    EMOJI_GROUPS.map((g) => ({ ...g, items: g.items.filter((i) => fits()(i.emoji)) })).filter((g) => g.items.length > 0),
  );
  const results = createMemo(() => searchEmoji(groups().flatMap((g) => g.items), query()));
  const recents = createMemo(() => recent().filter(fits()));

  onMount(() => search.focus());

  function pick(emoji: string) {
    setRecent(rememberEmoji(emoji));
    props.onSelect(emoji);
  }

  function chooseTone(t: SkinTone) {
    setTone(t);
    saveTone(t);
    setToneOpen(false);
  }

  function jump(index: number) {
    setQuery("");
    queueMicrotask(() => {
      const section = scroller.querySelector<HTMLElement>(`[data-section="${index}"]`);
      if (section) scroller.scrollTo({ top: section.offsetTop - scroller.offsetTop });
    });
  }

  return (
    <div class="ep">
      <div class="ep-top">
        <input
          ref={search}
          class="ep-search"
          type="search"
          placeholder="Search emoji"
          autocomplete="off"
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              const first = results()[0];
              if (first) pick(withTone(first, tone()));
            }
          }}
        />
        <button type="button" class="ep-tone" aria-label="Skin tone" title="Skin tone" onClick={() => setToneOpen(!toneOpen())}>
          {TONE_SWATCHES[tone()]}
        </button>
      </div>
      <Show when={toneOpen()}>
        <div class="ep-tones">
          <For each={SKIN_TONES}>
            {(t) => (
              <button type="button" class="ep-emoji" classList={{ chosen: t === tone() }} onClick={() => chooseTone(t)}>
                {TONE_SWATCHES[t]}
              </button>
            )}
          </For>
        </div>
      </Show>
      <Show when={!query()}>
        <div class="ep-tabs">
          <Show when={recents().length > 0}>
            <button type="button" class="ep-tab" title="Recent" aria-label="Recent" onClick={() => jump(-1)}>
              🕘
            </button>
          </Show>
          <For each={groups()}>
            {(g, i) => (
              <button type="button" class="ep-tab" title={g.name} aria-label={g.name} onClick={() => jump(i())}>
                {g.icon}
              </button>
            )}
          </For>
        </div>
      </Show>
      <div class="ep-scroll" ref={scroller}>
        <Show
          when={!query()}
          fallback={
            <Show when={results().length > 0} fallback={<div class="ep-empty">No emoji found</div>}>
              <div class="ep-grid">
                <For each={results()}>{(item) => <Cell emoji={withTone(item, tone())} name={item.name} onPick={pick} />}</For>
              </div>
            </Show>
          }
        >
          <Show when={recents().length > 0}>
            <div class="ep-section" data-section="-1">
              <div class="ep-title">Recent</div>
              <div class="ep-grid">
                <For each={recents()}>{(emoji) => <Cell emoji={emoji} name="" onPick={pick} />}</For>
              </div>
            </div>
          </Show>
          <For each={groups()}>
            {(g, i) => (
              <div class="ep-section" data-section={i()}>
                <div class="ep-title">{g.name}</div>
                <div class="ep-grid">
                  <For each={g.items}>{(item) => <Cell emoji={withTone(item, tone())} name={item.name} onPick={pick} />}</For>
                </div>
              </div>
            )}
          </For>
        </Show>
      </div>
    </div>
  );
}

function Cell(props: { emoji: string; name: string; onPick: (emoji: string) => void }) {
  return (
    <button type="button" class="ep-emoji" title={props.name} onClick={() => props.onPick(props.emoji)}>
      {props.emoji}
    </button>
  );
}

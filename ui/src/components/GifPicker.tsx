import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, errorText } from "../lib/core";
import { gifColumns, gifCustomerId, gifLocale, type Gif, type GifStatus } from "../lib/gifs";
import "./GifPicker.css";

/** Typing pauses this long before searching. */
const SEARCH_DELAY_MS = 350;

/**
 * The composer's GIF picker, like the phone keyboard's: trending GIFs, or a search, from KLIPY. Clicking one sends it.
 * KLIPY's rules: the search box says "Search KLIPY", results stay in their order and on their own, and the pictures
 * load straight from KLIPY.
 */
export function GifPicker(props: { onPick: (gif: Gif) => void }) {
  let search: HTMLInputElement | undefined;
  let keyField: HTMLInputElement | undefined;
  let scroller: HTMLDivElement | undefined;
  const [status, setStatus] = createSignal<GifStatus | null>(null);
  const [editingKey, setEditingKey] = createSignal(false);
  const [keyDraft, setKeyDraft] = createSignal("");
  const [savingKey, setSavingKey] = createSignal(false);
  const [keyError, setKeyError] = createSignal<string | null>(null);
  const [query, setQuery] = createSignal("");
  const [searched, setSearched] = createSignal("");
  const [gifs, setGifs] = createSignal<Gif[]>([]);
  const [page, setPage] = createSignal(1);
  const [hasNext, setHasNext] = createSignal(false);
  const [loading, setLoading] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const customerId = gifCustomerId();
  const locale = gifLocale();
  const columns = createMemo(() => gifColumns(gifs(), 2));
  const needsKey = () => status() !== null && (!status()!.configured || editingKey());
  // Each search's answer is used only if it's still the latest.
  let asked = 0;

  onMount(() => {
    void core
      .gifStatus()
      .then((s) => {
        setStatus(s);
        if (s.configured) {
          queueMicrotask(() => search?.focus());
          void load(searched(), 1);
        } else {
          queueMicrotask(() => keyField?.focus());
        }
      })
      .catch((e) => {
        setStatus({ configured: true, builtIn: true });
        setError(errorText(e));
      });
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(
    on(query, (q) => {
      clearTimeout(timer);
      timer = setTimeout(() => setSearched(q.trim()), q.trim() ? SEARCH_DELAY_MS : 0);
    }),
  );
  onCleanup(() => clearTimeout(timer));

  createEffect(
    on(
      searched,
      (q) => {
        if (status()?.configured && !editingKey()) void load(q, 1);
      },
      { defer: true },
    ),
  );

  async function load(q: string, p: number) {
    const ask = ++asked;
    setLoading(true);
    if (p === 1) setError(null);
    try {
      const answer = await core.gifSearch(q, p, customerId, locale);
      if (ask !== asked) return;
      setGifs(p === 1 ? answer.gifs : [...gifs(), ...answer.gifs]);
      setPage(p);
      setHasNext(answer.hasNext && answer.gifs.length > 0);
      if (p === 1 && scroller) scroller.scrollTop = 0;
    } catch (e) {
      if (ask === asked) setError(errorText(e));
    } finally {
      if (ask === asked) setLoading(false);
    }
  }

  async function saveKey(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = keyDraft().trim();
    if (!trimmed) {
      setKeyError("Paste a KLIPY API key first");
      return;
    }
    setSavingKey(true);
    setKeyError(null);
    try {
      const next = await core.setGifKey(trimmed);
      setStatus(next);
      setKeyDraft("");
      setEditingKey(false);
      setGifs([]);
      setError(null);
      if (next.configured) {
        queueMicrotask(() => search?.focus());
        void load(searched(), 1);
      }
    } catch (err) {
      setKeyError(errorText(err));
    } finally {
      setSavingKey(false);
    }
  }

  async function removeKey() {
    setSavingKey(true);
    setKeyError(null);
    try {
      const next = await core.setGifKey(null);
      setStatus(next);
      setKeyDraft("");
      setEditingKey(false);
      setGifs([]);
      setError(null);
      queueMicrotask(() => keyField?.focus());
    } catch (err) {
      setKeyError(errorText(err));
    } finally {
      setSavingKey(false);
    }
  }

  function openKeyEditor() {
    setKeyDraft("");
    setKeyError(null);
    setEditingKey(true);
    queueMicrotask(() => keyField?.focus());
  }

  function onScroll() {
    if (!scroller || loading() || !hasNext()) return;
    if (scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - 300) void load(searched(), page() + 1);
  }

  return (
    <div class="gp">
      <Show
        when={!needsKey()}
        fallback={
          <form class="gp-setup" onSubmit={saveKey}>
            <div class="gp-setup-text">
              Paste a KLIPY API key to search and send GIFs in this build.{" "}
              <button
                type="button"
                class="gp-link"
                onClick={() => void openUrl("https://partner.klipy.com").catch((e) => setKeyError(errorText(e)))}
              >
                Get a free key
              </button>
            </div>
            <input
              ref={keyField}
              class="ep-search"
              type="password"
              placeholder="KLIPY API key"
              autocomplete="off"
              value={keyDraft()}
              disabled={savingKey()}
              onInput={(e) => setKeyDraft(e.currentTarget.value)}
            />
            <Show when={keyError()}>
              <div class="gp-setup-error">{keyError()}</div>
            </Show>
            <div class="gp-setup-actions">
              <button type="submit" class="gp-button primary" disabled={savingKey() || !keyDraft().trim()}>
                {savingKey() ? "Saving…" : "Save"}
              </button>
              <Show when={status()?.configured}>
                <button type="button" class="gp-button" disabled={savingKey()} onClick={removeKey}>
                  Remove key
                </button>
                <button
                  type="button"
                  class="gp-button"
                  disabled={savingKey()}
                  onClick={() => {
                    setEditingKey(false);
                    queueMicrotask(() => search?.focus());
                  }}
                >
                  Cancel
                </button>
              </Show>
            </div>
          </form>
        }
      >
        <input
          ref={search}
          class="ep-search"
          type="search"
          placeholder="Search KLIPY"
          autocomplete="off"
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              clearTimeout(timer);
              setSearched(query().trim());
            }
          }}
        />
        <div class="gp-scroll" ref={scroller} onScroll={onScroll}>
          <Show when={error()}>
            <div class="ep-empty">{error()}</div>
          </Show>
          <Show when={!error() && !loading() && gifs().length === 0 && status() !== null}>
            <div class="ep-empty">No GIFs found</div>
          </Show>
          <div class="gp-grid">
            <For each={columns()}>
              {(column) => (
                <div class="gp-column">
                  <For each={column}>
                    {(gif) => (
                      <button
                        type="button"
                        class="gp-gif"
                        title={gif.title}
                        aria-label={gif.title}
                        style={{
                          "aspect-ratio": `${gif.width || 1} / ${gif.height || 1}`,
                          "background-image": gif.placeholder ? `url("${gif.placeholder}")` : undefined,
                        }}
                        onClick={() => props.onPick(gif)}
                      >
                        <img src={gif.preview} alt="" loading="lazy" decoding="async" draggable={false} />
                      </button>
                    )}
                  </For>
                </div>
              )}
            </For>
          </div>
          <Show when={loading()}>
            <div class="gp-loading">Loading…</div>
          </Show>
        </div>
      </Show>
      <div class="gp-footer">
        <Show when={status() && !status()!.builtIn && status()!.configured && !editingKey()}>
          <button type="button" class="gp-link gp-change-key" onClick={openKeyEditor}>
            Change key
          </button>
        </Show>
        <div class="gp-credit">Powered by KLIPY</div>
      </div>
    </div>
  );
}

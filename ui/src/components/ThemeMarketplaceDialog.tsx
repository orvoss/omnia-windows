import { For, Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, errorText, type MarketplaceTheme } from "../lib/core";
import { importThemeBytes } from "../lib/themes";
import { type LibraryTheme, type VsCodeTheme } from "../lib/vscode-theme";
import { Icon } from "./Icon";
import { ThemePicker } from "./ThemePicker";
import "./ThemeMarketplaceDialog.css";

export const OPEN_VSX_THEMES_URL = "https://open-vsx.org/?category=Themes";
export const VSCODE_THEMES_URL = "https://vscodethemes.com";

const QUICK_FILTERS = [
  { label: "Popular", query: "" },
  { label: "Catppuccin", query: "catppuccin" },
  { label: "Tokyo Night", query: "tokyo night" },
  { label: "Nord", query: "nord" },
  { label: "Gruvbox", query: "gruvbox" },
  { label: "Rosé Pine", query: "rose pine" },
  { label: "GitHub", query: "github theme" },
  { label: "Solarized", query: "solarized" },
];

export function formatDownloads(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(count >= 100_000 ? 0 : 1).replace(/\.0$/, "")}k`;
  return String(count);
}

/**
 * In-app VS Code colour theme marketplace powered by Open VSX: search and browse themes, install `.vsix` extensions in
 * one click (synced to all devices), or open external compatible marketplaces.
 */
export function ThemeMarketplaceDialog(props: {
  selected: VsCodeTheme | null;
  onSelect: (theme: VsCodeTheme | null) => void;
  onImportFile: () => void;
  onClose: () => void;
}) {
  const [query, setQuery] = createSignal("");
  const [items, setItems] = createSignal<MarketplaceTheme[]>([]);
  const [nextOffset, setNextOffset] = createSignal(0);
  const [hasMore, setHasMore] = createSignal(false);
  const [loading, setLoading] = createSignal(true);
  const [loadingMore, setLoadingMore] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [installingId, setInstallingId] = createSignal<string | null>(null);
  const [installedIds, setInstalledIds] = createSignal<Set<string>>(new Set());
  const [status, setStatus] = createSignal<string | null>(null);
  const [pickedVariants, setPickedVariants] = createSignal<LibraryTheme[] | null>(null);
  const [brokenIcons, setBrokenIcons] = createSignal<Set<string>>(new Set());

  let searchInput: HTMLInputElement | undefined;
  let requestSeq = 0;

  async function fetchPage(q: string, offset: number, append: boolean) {
    const seq = ++requestSeq;
    if (append) setLoadingMore(true);
    else {
      setLoading(true);
      setError(null);
    }
    try {
      const page = await core.searchMarketplaceThemes(q, offset);
      if (seq !== requestSeq) return;
      setItems((prev) => {
        if (!append) return page.themes;
        const seen = new Set(prev.map((x) => x.id));
        return [...prev, ...page.themes.filter((x) => !seen.has(x.id))];
      });
      setNextOffset(page.nextOffset);
      setHasMore(page.hasMore);
    } catch (e) {
      if (seq !== requestSeq) return;
      setError(errorText(e));
    } finally {
      if (seq === requestSeq) {
        setLoading(false);
        setLoadingMore(false);
      }
    }
  }

  onMount(() => {
    queueMicrotask(() => searchInput?.focus());
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });

  createEffect(
    on(query, (q) => {
      const timer = setTimeout(() => void fetchPage(q, 0, false), q.trim() === "" ? 0 : 260);
      onCleanup(() => clearTimeout(timer));
    }),
  );

  async function install(item: MarketplaceTheme) {
    if (installingId()) return;
    setInstallingId(item.id);
    setError(null);
    setStatus(null);
    setPickedVariants(null);
    try {
      const buf = await core.downloadMarketplaceTheme(item.downloadUrl);
      const themes = await importThemeBytes(new Uint8Array(buf), `${item.name}.vsix`);
      if (themes.length === 0) {
        setError(`"${item.displayName}" doesn't contain any VS Code colour themes (it may be an icon pack).`);
        return;
      }
      setInstalledIds((prev) => new Set(prev).add(item.id));
      if (themes.length === 1) {
        props.onSelect(themes[0]);
        setStatus(`Installed and applied "${themes[0].name}".`);
      } else {
        setPickedVariants(themes);
        setStatus(`Imported ${themes.length} themes from "${item.displayName}". Choose one below to apply.`);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setInstallingId(null);
    }
  }

  function openExternal(url: string) {
    void openUrl(url).catch((e) => setError(errorText(e)));
  }

  function markIconBroken(id: string) {
    setBrokenIcons((prev) => {
      if (prev.has(id)) return prev;
      const next = new Set(prev);
      next.add(id);
      return next;
    });
  }

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <div class="dialog theme-marketplace-dialog" role="dialog" aria-label="Theme Marketplace">
        <div class="theme-marketplace-head">
          <div class="theme-marketplace-title">
            <h2>Theme Marketplace</h2>
            <p class="settings-note">Browse VS Code colour themes from Open VSX. Installed themes sync to all your devices.</p>
          </div>
          <button class="icon-button theme-marketplace-close" aria-label="Close" title="Close (Esc)" onClick={props.onClose}>
            <Icon name="close" size={16} />
          </button>
        </div>

        <div class="theme-marketplace-controls">
          <div class="theme-marketplace-search">
            <Icon name="search" size={15} />
            <input
              ref={searchInput}
              type="text"
              class="field"
              placeholder="Search Open VSX themes (e.g. Catppuccin, Nord, Tokyo Night)…"
              aria-label="Search Open VSX themes"
              spellcheck={false}
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
            />
            <Show when={query() !== ""}>
              <button
                class="icon-button theme-marketplace-clear"
                aria-label="Clear search"
                onClick={() => {
                  setQuery("");
                  searchInput?.focus();
                }}
              >
                <Icon name="close" size={13} />
              </button>
            </Show>
          </div>
          <div class="theme-marketplace-chips" role="group" aria-label="Popular theme searches">
            <For each={QUICK_FILTERS}>
              {(chip) => (
                <button
                  type="button"
                  class="theme-marketplace-chip"
                  classList={{ active: query().trim().toLowerCase() === chip.query }}
                  onClick={() => setQuery(chip.query)}
                >
                  {chip.label}
                </button>
              )}
            </For>
          </div>
        </div>

        <Show when={error()}>
          {(msg) => (
            <div class="theme-marketplace-banner error" role="alert">
              <span>{msg()}</span>
              <button class="icon-button" aria-label="Dismiss" onClick={() => setError(null)}>
                <Icon name="close" size={14} />
              </button>
            </div>
          )}
        </Show>

        <Show when={status()}>
          {(msg) => (
            <div class="theme-marketplace-banner success" role="status">
              <span>{msg()}</span>
              <button class="icon-button" aria-label="Dismiss" onClick={() => setStatus(null)}>
                <Icon name="close" size={14} />
              </button>
            </div>
          )}
        </Show>

        <Show when={pickedVariants()}>
          {(list) => (
            <div class="theme-marketplace-variants">
              <div class="theme-marketplace-variants-head">
                <strong>Choose a variant</strong>
                <button type="button" class="button quiet" onClick={() => setPickedVariants(null)}>
                  Hide
                </button>
              </div>
              <ThemePicker
                choices={list().map((theme) => ({ theme, removable: false }))}
                selected={props.selected}
                only
                onSelect={(theme) => props.onSelect(theme)}
              />
            </div>
          )}
        </Show>

        <div class="theme-marketplace-list">
          <Show
            when={!loading()}
            fallback={<p class="theme-marketplace-empty">Searching Open VSX…</p>}
          >
            <Show
              when={items().length > 0}
              fallback={
                <p class="theme-marketplace-empty">
                  {query().trim() ? `No themes found for "${query().trim()}".` : "Couldn't load themes from Open VSX."}
                </p>
              }
            >
              <For each={items()}>
                {(item) => {
                  const busy = () => installingId() === item.id;
                  const done = () => installedIds().has(item.id);
                  return (
                    <div class="theme-marketplace-row">
                      <div class="theme-marketplace-icon" aria-hidden="true">
                        <Show
                          when={item.iconUrl && !brokenIcons().has(item.id)}
                          fallback={<Icon name="palette" size={18} />}
                        >
                          <img src={item.iconUrl!} alt="" loading="lazy" onError={() => markIconBroken(item.id)} />
                        </Show>
                      </div>
                      <div class="theme-marketplace-meta">
                        <div class="theme-marketplace-name-line">
                          <span class="theme-marketplace-name">{item.displayName}</span>
                          <span class="theme-marketplace-author">{item.namespace}</span>
                          <span class="theme-marketplace-downloads" title={`${item.downloads.toLocaleString()} downloads`}>
                            {formatDownloads(item.downloads)}
                          </span>
                        </div>
                        <Show when={item.description}>
                          <small class="theme-marketplace-desc">{item.description}</small>
                        </Show>
                      </div>
                      <div class="theme-marketplace-actions">
                        <button
                          type="button"
                          class="icon-button theme-marketplace-ext"
                          title="View on Open VSX"
                          aria-label={`View ${item.displayName} on Open VSX`}
                          onClick={() => openExternal(item.pageUrl)}
                        >
                          <Icon name="openWith" size={15} />
                        </button>
                        <button
                          type="button"
                          class="button"
                          classList={{ secondary: done() }}
                          disabled={installingId() !== null}
                          onClick={() => void install(item)}
                        >
                          {busy() ? "Installing…" : done() ? "Installed" : "Install"}
                        </button>
                      </div>
                    </div>
                  );
                }}
              </For>
              <Show when={hasMore()}>
                <div class="theme-marketplace-more">
                  <button
                    type="button"
                    class="button secondary"
                    disabled={loadingMore()}
                    onClick={() => void fetchPage(query(), nextOffset(), true)}
                  >
                    {loadingMore() ? "Loading…" : "Load more"}
                  </button>
                </div>
              </Show>
            </Show>
          </Show>
        </div>

        <div class="theme-marketplace-foot">
          <div class="theme-marketplace-links">
            <button type="button" class="theme-marketplace-link" onClick={() => openExternal(OPEN_VSX_THEMES_URL)}>
              Open VSX
              <Icon name="openWith" size={13} />
            </button>
            <button type="button" class="theme-marketplace-link" onClick={() => openExternal(VSCODE_THEMES_URL)}>
              VS Code Themes
              <Icon name="openWith" size={13} />
            </button>
            <button
              type="button"
              class="theme-marketplace-link"
              onClick={() => {
                props.onClose();
                props.onImportFile();
              }}
            >
              Import .json / .vsix…
            </button>
          </div>
          <button type="button" class="button" onClick={props.onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}

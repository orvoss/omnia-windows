import { For, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from "solid-js";
import { core, errorText, type ClipboardSyncStatus, type DesktopChange, type DesktopSettings, type Sound } from "../lib/core";
import { session, signedOut } from "../lib/session";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { AppearanceSettings, THEMES } from "./AppearanceSettings";
import { appearance, setAppearance, setTheme, theme, type Theme } from "../lib/appearance";
import { TARGET_LANGUAGES, changeTranslation, languageName, translationInfo } from "../lib/translation";
import { askForGeminiKey } from "./TranslateBar";
import { FavouriteReactions } from "./FavouriteReactions";
import { favourites } from "../lib/reactionFavourites";
import { AdBlockingSettings } from "./AdBlockingSettings";
import { openBugReport } from "../lib/bugReport";
import { checkForUpdate, installUpdate, updateState } from "../lib/updates";
import { BlockedSettings, SessionsSettings } from "./AccountSettings";
import { formatButton, setFormatButton } from "../lib/composerPrefs";
import { setLinkPreviewsOn } from "../lib/linkPreviews";
import { listTime } from "../lib/format";
import { levelOf } from "../lib/notificationSettings";
import { overlays, showToast } from "../lib/overlays";
import {
  SETTINGS_GROUPS,
  appearanceSummary,
  computerSummary,
  notificationsSummary,
  reactionsSummary,
  translationSummary,
  type RowKind,
  type SettingsRow,
} from "../lib/settingsRows";
import {
  closeSettings,
  escapeAction,
  focusSettingsSearch,
  openSettings,
  rememberSection,
  searchFocusRequest,
  settingsKeyAction,
  settingsOpen,
  settingsSection,
  type SectionId,
} from "../lib/settingsNav";
import { anchorId, searchSettings, type SettingEntry } from "./settingsIndex";
import { Icon } from "./Icon";
import { NotificationSettings } from "./NotificationSettings";
import { ProfileHeader, ProfileHero } from "./ProfileHero";
import { Toggle } from "./Toggle";
import {
  badgeSettingDetail,
  badgeSettingLabel,
  closeToTrayDetail,
  closeToTrayLabel,
  formatShortcut,
  isMac,
  startAtLoginDetail,
  startAtLoginLabel,
  systemLanguageLabel,
} from "../lib/platform";
import "./Settings.css";

const PAGE_TITLES: Record<SectionId, string> = {
  notifications: "Notifications",
  appearance: "Appearance",
  translation: "Translation",
  ads: "Ad Blocking",
  reactions: "Reactions and Writing",
  computer: "This Computer",
  account: "Account",
  about: "About omnia",
};

const ROWS: SettingsRow[] = SETTINGS_GROUPS.flat();
const rowOf = (kind: RowKind) => ROWS.find((r) => r.kind === kind)!;
const titleOf = (section: SettingEntry["section"]) => rowOf(section).title;

/** Below this width the window is one column: the list of sections, then a page with a back arrow. */
const NARROW_QUERY = "(max-width: 699px)";

/**
 * Mounts Settings when it's open and listens for its keys: Ctrl+, opens it from anywhere (the composer too) and, when
 * it's open, focuses its search; Ctrl+F does the same while it's open, instead of chat search.
 */
export function SettingsHost() {
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      const action = settingsKeyAction(e, settingsOpen());
      if (!action) return;
      // Over a dialog of its own, nothing opens beneath it.
      if (action === "open" && (overlays.dialog() || document.querySelector(".dialog-backdrop"))) return;
      e.preventDefault();
      e.stopPropagation();
      if (action === "open") openSettings();
      else focusSettingsSearch();
    };
    // Capturing, so chat search's Ctrl+F doesn't see it.
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));
  });
  return (
    <Show when={settingsOpen()}>
      <Settings onClose={closeSettings} />
    </Show>
  );
}

/** Scrolls to a setting's element and flashes it; the page may only just have been shown, so it waits a few frames. */
function reveal(anchor: string | undefined, scroller: () => HTMLElement | undefined, focus = false) {
  let tries = 0;
  const attempt = () => {
    if (!anchor) return void scroller()?.scrollTo({ top: 0 });
    const el = document.getElementById(anchorId(anchor));
    if (!el) {
      if (++tries < 30) requestAnimationFrame(attempt);
      return;
    }
    el.scrollIntoView({ block: "center", behavior: "smooth" });
    // Picked with the keyboard: the setting's control takes the focus, so Space or Enter works it at once.
    if (focus) {
      const control = el.matches("button, select, input") ? el : el.querySelector<HTMLElement>("input, select, button");
      control?.focus({ preventScroll: true });
    }
    el.classList.remove("setting-flash");
    void el.offsetWidth;
    el.classList.add("setting-flash");
    setTimeout(() => el.classList.remove("setting-flash"), 1600);
  };
  requestAnimationFrame(attempt);
}

/**
 * omnia's settings, a screen over the inbox: a sidebar of sections (the profile and a search at its top) and the
 * chosen section's page beside it, scrolling on its own. Under 700 px it is one column: the sections, then a page with
 * a back arrow. The pages are notifications, appearance (light or dark, the colour theme, colours and chat style),
 * translation, ad blocking, reactions and writing, how omnia runs on this computer, the account, and about.
 */
export function Settings(props: { onClose: () => void }) {
  const [desktop, { mutate, refetch }] = createResource(() => core.desktopSettings());
  const [clipStatus, { mutate: mutateClipStatus, refetch: refetchClipStatus }] = createResource(() => core.clipboardSyncStatus());
  const [app] = createResource(() => core.appInfo());
  const section = settingsSection;
  const [error, setError] = createSignal<string | null>(null);
  const [query, setQuery] = createSignal("");
  const mq = window.matchMedia?.(NARROW_QUERY);
  const [narrow, setNarrow] = createSignal(mq?.matches ?? false);
  // In one column: whether the page (not the list of sections) shows.
  const [showPage, setShowPage] = createSignal(false);
  const [adsResetKey, setAdsResetKey] = createSignal(0);
  let searchBox: HTMLInputElement | undefined;
  let scroller: HTMLDivElement | undefined;

  onMount(() => {
    // Ready to type, like other desktop apps' settings: the search box has focus when Settings opens.
    queueMicrotask(() => searchBox?.focus());
    const onChange = (e: MediaQueryListEvent) => setNarrow(e.matches);
    mq?.addEventListener("change", onChange);
    onCleanup(() => mq?.removeEventListener("change", onChange));

    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const overlayOpen = !!overlays.dialog() || !!overlays.contextMenu() || !!document.querySelector(".dialog-backdrop");
      const action = escapeAction({ overlayOpen, query: query(), narrow: narrow(), pageShown: showPage() });
      if (action === "ignore") return;
      e.preventDefault();
      e.stopPropagation();
      if (action === "clear-search") setQuery("");
      else {
        const subpageBack = document.querySelector<HTMLButtonElement>("[data-settings-subpage-back]");
        if (subpageBack) subpageBack.click();
        else if (action === "back") setShowPage(false);
        else props.onClose();
      }
    };
    // Capturing, so what's behind Settings (the chat's side pane, selecting chats) doesn't take the Esc too.
    window.addEventListener("keydown", onKey, true);
    onCleanup(() => window.removeEventListener("keydown", onKey, true));

    if ("__TAURI_INTERNALS__" in window) {
      let unlisten: (() => void) | undefined;
      let unlistenClip: (() => void) | undefined;
      listen("desktop-settings-changed", () => {
        void refetch();
        void refetchClipStatus();
      }).then((fn) => {
        unlisten = fn;
      });
      listen<ClipboardSyncStatus>("clipboard-sync-status", (e) => {
        mutateClipStatus(e.payload);
      }).then((fn) => {
        unlistenClip = fn;
      });
      onCleanup(() => {
        unlisten?.();
        unlistenClip?.();
      });
    }
  });

  createEffect(
    on(
      searchFocusRequest,
      () => {
        setShowPage(false);
        queueMicrotask(() => {
          searchBox?.focus();
          searchBox?.select();
        });
      },
      { defer: true },
    ),
  );

  const results = createMemo(() => searchSettings(query(), titleOf));
  // The result Enter opens, moved with the arrow keys; the first again when the query changes.
  const [picked, setPicked] = createSignal(0);
  createEffect(on(query, () => setPicked(0)));

  function show(kind: SectionId, anchor?: string, focus = false) {
    if (kind === "ads") setAdsResetKey((k) => k + 1);
    rememberSection(kind);
    setShowPage(true);
    reveal(anchor, () => scroller, focus);
  }

  function onSearchKey(e: KeyboardEvent) {
    const n = results().length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (!n) return;
      e.preventDefault();
      setPicked((picked() + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
      document.querySelector(".settings-result.picked")?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && n) {
      e.preventDefault();
      const entry = results()[Math.min(picked(), n - 1)];
      setQuery("");
      show(entry.section, entry.anchor, true);
    }
  }

  async function signOut() {
    props.onClose();
    try {
      await core.logout();
    } finally {
      signedOut();
    }
  }

  // The message cards follow the saved setting (the change rolls back when it fails).
  createEffect(() => {
    const d = desktop();
    if (d) setLinkPreviewsOn(d.linkPreviews !== false);
  });

  async function change(next: DesktopChange, apply: (s: DesktopSettings) => DesktopSettings) {
    const before = desktop();
    if (before) mutate(apply(before));
    setError(null);
    try {
      await core.setDesktopSetting(next);
      if (next.type.startsWith("clipboard")) void refetchClipStatus();
    } catch (e) {
      if (before) mutate(before);
      setError(errorText(e));
    }
  }

  async function copyRecentItem(id: number) {
    setError(null);
    try {
      await core.copyRecentClipboard(id);
      showToast("Copied to clipboard");
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function saveRecentItem(id: number) {
    setError(null);
    try {
      const saved = await core.saveRecentClipboard(id);
      showToast(`Saved ${saved}`);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function clearRecentItems() {
    setError(null);
    try {
      await core.clearRecentClipboard();
      void refetchClipStatus();
    } catch (e) {
      setError(errorText(e));
    }
  }

  const toggle = (
    type: Exclude<DesktopChange["type"], "sound" | "theme" | "clipboardMaxMb" | "clipboardDownloadDir">,
    key: keyof DesktopSettings,
    on: boolean,
  ) => change({ type, on }, (s) => ({ ...s, [key]: on }));

  const setClipboardMaxMb = (mb: number) =>
    change({ type: "clipboardMaxMb", mb }, (s) => ({ ...s, clipboardMaxMb: mb }));

  const setClipboardDownloadDir = (path: string | null) =>
    change({ type: "clipboardDownloadDir", path }, (s) => ({ ...s, clipboardDownloadDir: path }));

  async function chooseClipboardDownloadDir() {
    if (!("__TAURI_INTERNALS__" in window)) return;
    try {
      const picked = await openDialog({ directory: true, multiple: false, title: "Choose clipboard download folder" });
      if (typeof picked === "string" && picked.trim()) {
        await setClipboardDownloadDir(picked);
      }
    } catch (e) {
      setError(errorText(e));
    }
  }

  const setSound = (key: string, sound: Sound) =>
    change({ type: "sound", key, sound }, (s) => {
      const sounds = { ...s.sounds };
      if (sound === "default") delete sounds[key];
      else sounds[key] = sound;
      return { ...s, sounds };
    });

  function changeTheme(theme: Theme) {
    setTheme(theme);
    change({ type: "theme", theme }, (s) => ({ ...s, theme }));
    // Light or dark is synced with the other devices.
    const before = appearance();
    setAppearance({ ...before, mode: theme });
    core.setAppearance({ ...before, mode: theme }).catch((e) => {
      setAppearance(before);
      setError(errorText(e));
    });
  }

  function updateText(): string {
    const u = updateState();
    switch (u.kind) {
      case "checking":
        return "Looking for a newer build…";
      case "upToDate":
        return "This is the newest build";
      case "available":
        return `omnia ${u.update.version} is out`;
      case "installing":
        return `Downloading omnia ${u.update.version}…`;
      case "failed":
        return `Couldn't update: ${u.message}`;
      default:
        return "omnia looks by itself every few hours";
    }
  }

  function summary(kind: RowKind, s: DesktopSettings | undefined): string {
    if (kind === "about") return `omnia ${app()?.version ?? ""} · free software, GNU AGPL 3.0`;
    if (!s) return "";
    switch (kind) {
      case "notifications": {
        const levels = session.networks().filter((n) => levelOf(session.settings.network_notifications, n) !== "all").length;
        return notificationsSummary(s.notifications, levels);
      }
      case "appearance":
        return appearanceSummary(THEMES.find((t) => t.theme === theme())?.label ?? "", appearance().theme);
      case "translation":
        return translationSummary(!!translationInfo()?.hasGeminiKey);
      case "ads":
        return "Posts marked as ads, hidden and reported";
      case "reactions":
        return reactionsSummary(favourites().length, formatButton());
      case "computer":
        return computerSummary(s);
      case "account":
        return "Sessions, blocked people, sign out";
      default:
        return "";
    }
  }

  /** Checks for a newer build, or installs the one found. */
  function updateAction() {
    const u = updateState().kind;
    if (u === "available") void installUpdate();
    else if (u !== "checking" && u !== "installing") void checkForUpdate();
  }

  function updateButton(): string {
    switch (updateState().kind) {
      case "available":
        return "Install";
      case "checking":
        return "Checking…";
      case "installing":
        return "Installing…";
      default:
        return "Check now";
    }
  }

  const open = (row: SettingsRow) => show(row.kind);
  const openResult = (entry: SettingEntry) => show(entry.section, entry.anchor);

  return (
    <div class="settings-screen" classList={{ narrow: narrow(), "page-shown": showPage() }} role="dialog" aria-label="Settings">
      <button class="icon-button settings-close" aria-label="Close" title="Close (Esc)" onClick={props.onClose}>
        ✕
      </button>
      <aside class="settings-sidebar">
        {/* macOS: the strip under the traffic lights moves the window (hidden elsewhere, `Settings.css`). */}
        <div class="settings-drag" data-tauri-drag-region="" />
        <h2 class="settings-sidebar-title">Settings</h2>
        <ProfileHeader onClick={() => show("account")} />
        <div class="settings-search">
          <Icon name="search" size={16} />
          <input
            ref={searchBox}
            type="text"
            class="field"
            placeholder="Search settings"
            aria-label="Search settings"
            title={`Search settings (${formatShortcut("Ctrl+F")})`}
            spellcheck={false}
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
            onKeyDown={onSearchKey}
          />
          <Show when={query() !== ""}>
            <button
              class="icon-button settings-search-clear"
              aria-label="Clear search"
              title="Clear search (Esc)"
              onClick={() => {
                setQuery("");
                searchBox?.focus();
              }}
            >
              <Icon name="close" size={14} />
            </button>
          </Show>
        </div>
        <nav class="settings-nav" aria-label="Sections">
          <Show
            when={query().trim() === ""}
            fallback={
              <Show when={results().length > 0} fallback={<p class="settings-note settings-no-results">No setting matches "{query().trim()}".</p>}>
                <For each={results()}>
                  {(entry, i) => {
                    const row = rowOf(entry.section);
                    return (
                      <button
                        class="settings-row settings-result"
                        classList={{ picked: i() === picked() }}
                        onClick={() => openResult(entry)}
                        onMouseMove={() => setPicked(i())}
                      >
                        <span class="settings-tile" style={{ background: row.color }} aria-hidden="true">
                          <Icon name={row.icon} size={16} />
                        </span>
                        <span class="settings-row-text">
                          <span class="settings-row-title">{entry.label}</span>
                          <small class="keep">{row.title}</small>
                        </span>
                      </button>
                    );
                  }}
                </For>
              </Show>
            }
          >
            <For each={SETTINGS_GROUPS}>
              {(group) => (
                <div class="settings-nav-group">
                  <For each={group}>
                    {(row) => (
                      <button
                        class="settings-row"
                        classList={{ active: row.kind === section() && (!narrow() || showPage()) }}
                        aria-current={row.kind === section() ? "page" : undefined}
                        onClick={() => open(row)}
                      >
                        <span class="settings-tile" style={{ background: row.color }} aria-hidden="true">
                          <Icon name={row.icon} size={19} />
                        </span>
                        <span class="settings-row-text">
                          <span class="settings-row-title">{row.title}</span>
                          <small>{summary(row.kind, desktop())}</small>
                        </span>
                        <Show when={narrow()}>
                          <span class="settings-chevron" aria-hidden="true">
                            <Icon name="chevronRight" size={18} />
                          </span>
                        </Show>
                      </button>
                    )}
                  </For>
                </div>
              )}
            </For>
          </Show>
        </nav>
      </aside>
      <main class="settings-main" ref={scroller}>
        <header class="settings-head">
          <Show when={narrow()}>
            <button class="icon-button" aria-label="Back to settings" title="Back (Esc)" onClick={() => setShowPage(false)}>
              <Icon name="back" size={20} />
            </button>
          </Show>
          <h2>{PAGE_TITLES[section()]}</h2>
        </header>
        <Show when={desktop()} fallback={<p class="settings-content">Loading…</p>}>
          {(s) => (
            <div class="settings-content settings-body settings-page">
              <Switch>
                <Match when={section() === "notifications"}>
                  <NotificationSettings settings={s()} onToggle={(key, on) => toggle(key, key, on)} onSound={setSound} onError={setError} />
                </Match>
                <Match when={section() === "appearance"}>
                  <AppearanceSettings theme={theme()} onTheme={changeTheme} onError={setError} />
                </Match>
                <Match when={section() === "translation"}>
                  <section>
                    <div class="settings-group">
                      <label class="settings-switch" id={anchorId("translation-language")}>
                        <span class="settings-switch-text">
                          Translate Into
                          <small>Chats in another language offer to translate; ⋮ → Translate chat does it by hand.</small>
                        </span>
                        <select
                          class="field settings-select"
                          value={translationInfo()?.target ?? ""}
                          onChange={(e) => changeTranslation({ type: "target", language: e.currentTarget.value || null }).catch((x) => setError(errorText(x)))}
                        >
                          <option value="">{systemLanguageLabel()}</option>
                          <For each={TARGET_LANGUAGES}>{(code) => <option value={code}>{languageName(code)}</option>}</For>
                        </select>
                      </label>
                      <div class="settings-switch" id={anchorId("translation-gemini")}>
                        <span class="settings-switch-text">
                          Gemini Key
                          <small>
                            {translationInfo()?.hasGeminiKey
                              ? "Set: Gemini translates when Telegram can't."
                              : "Telegram translates first. A free Gemini key translates when it can't."}
                          </small>
                        </span>
                        <button class="button secondary" onClick={askForGeminiKey}>
                          {translationInfo()?.hasGeminiKey ? "Change…" : "Add…"}
                        </button>
                      </div>
                    </div>
                    <p class="settings-note">Which chats are translated, and these settings, are this computer's.</p>
                  </section>
                </Match>
                <Match when={section() === "ads"}>
                  <AdBlockingSettings onError={setError} resetKey={adsResetKey()} />
                </Match>
                <Match when={section() === "reactions"}>
                  <section>
                    <h3>Reactions</h3>
                    <div class="settings-group">
                      <div class="settings-switch settings-stacked" id={anchorId("reactions-favourites")}>
                        <span class="settings-switch-text">
                          Favourites
                          <small>The ones a message's menu offers first. Drag one to move it; point at one and click its ✕ to take it out.</small>
                        </span>
                        <FavouriteReactions onError={setError} />
                      </div>
                    </div>
                    <p class="settings-note">Synced with omnia on your other devices.</p>
                  </section>
                  <section>
                    <h3>Writing</h3>
                    <div class="settings-group">
                      <Toggle
                        id="reactions-format"
                        label="Show the Text Formatting Button"
                        detail={`Aa beside the message box, for bold, italics, links and the rest. The shortcuts (${formatShortcut("Ctrl+B")}, ${formatShortcut("Ctrl+I")}, ...) work either way.`}
                        checked={formatButton()}
                        onChange={setFormatButton}
                      />
                    </div>
                    <p class="settings-note">This computer only.</p>
                  </section>
                  <section>
                    <h3>Messages</h3>
                    <div class="settings-group">
                      <Toggle
                        id="reactions-link-previews"
                        label="Link Previews"
                        detail="Show a preview card for links in messages."
                        checked={s().linkPreviews}
                        onChange={(on) => toggle("linkPreviews", "linkPreviews", on)}
                      />
                    </div>
                    <p class="settings-note">This computer only.</p>
                  </section>
                </Match>
                <Match when={section() === "computer"}>
                  <section>
                    <div class="settings-group">
                      <Toggle
                        id="computer-start"
                        label={startAtLoginLabel()}
                        detail={startAtLoginDetail(s().canStartWithComputer)}
                        checked={s().startWithComputer}
                        disabled={!s().canStartWithComputer}
                        onChange={(on) => toggle("startWithComputer", "startWithComputer", on)}
                      />
                      <Toggle
                        id="computer-taskbar"
                        label={badgeSettingLabel()}
                        detail={badgeSettingDetail()}
                        checked={s().taskbarCount}
                        onChange={(on) => toggle("taskbarCount", "taskbarCount", on)}
                      />
                      <Show when={isMac() && s().hasTray}>
                        <Toggle
                          id="computer-menu-bar-count"
                          label="Show Unread Count in the Menu Bar"
                          detail="The number beside omnia's menu bar icon."
                          checked={s().menuBarCount}
                          onChange={(on) => toggle("menuBarCount", "menuBarCount", on)}
                        />
                      </Show>
                      <Toggle
                        id="computer-clipboard"
                        label="Clipboard Sync"
                        detail={
                          s().clipboardSync
                            ? "On: text, images, and files you copy here sync with your other omnia devices. Passwords marked private are never sent."
                            : "Off: turn on to share copied text, images, and files between this computer and your other omnia devices."
                        }
                        checked={s().clipboardSync}
                        onChange={(on) => toggle("clipboardSync", "clipboardSync", on)}
                      />
                      <div class="settings-switch" id={anchorId("computer-clipboard-status")}>
                        <span class="settings-switch-text">
                          <span class="clipboard-status-title">
                            <span
                              class={`clipboard-status-dot ${clipStatus()?.state ?? (s().clipboardSync ? "active" : "off")}`}
                              aria-hidden="true"
                            />
                            Clipboard Sync Status
                          </span>
                          <small classList={{ "clipboard-status-error": clipStatus()?.state === "error" }}>
                            {clipStatus()?.summary ?? (s().clipboardSync ? "Clipboard Sync active" : "Clipboard Sync is off")}
                          </small>
                          <Show when={clipStatus()?.lastSent || clipStatus()?.lastReceived}>
                            <small class="clipboard-status-meta">
                              {[
                                clipStatus()?.lastSent
                                  ? `Last sent ${listTime(clipStatus()!.lastSent!.at)} (${clipStatus()!.lastSent!.label})`
                                  : null,
                                clipStatus()?.lastReceived
                                  ? `Last received ${listTime(clipStatus()!.lastReceived!.at)}${
                                      clipStatus()!.lastReceived!.deviceName ? ` from ${clipStatus()!.lastReceived!.deviceName}` : ""
                                    }`
                                  : null,
                              ]
                                .filter(Boolean)
                                .join(" · ")}
                            </small>
                          </Show>
                        </span>
                      </div>
                      <Show when={s().clipboardSync}>
                        <Toggle
                          id="computer-clipboard-send"
                          label="Send Clipboard"
                          detail="Share items copied on this computer with your other omnia devices."
                          checked={s().clipboardSend}
                          onChange={(on) => toggle("clipboardSend", "clipboardSend", on)}
                        />
                        <Toggle
                          id="computer-clipboard-receive"
                          label="Receive Clipboard"
                          detail="Accept items copied on your other omnia devices."
                          checked={s().clipboardReceive}
                          onChange={(on) => toggle("clipboardReceive", "clipboardReceive", on)}
                        />
                        <Show when={s().clipboardReceive}>
                          <Toggle
                            id="computer-clipboard-auto-copy"
                            label="Auto-Copy Received Items"
                            detail="Put incoming text, images, and files straight onto this computer's clipboard so you can paste right away."
                            checked={s().clipboardAutoCopy}
                            onChange={(on) => toggle("clipboardAutoCopy", "clipboardAutoCopy", on)}
                          />
                        </Show>
                        <Toggle
                          id="computer-clipboard-images"
                          label="Sync Images"
                          detail="Share copied screenshots and images alongside text."
                          checked={s().clipboardImages}
                          onChange={(on) => toggle("clipboardImages", "clipboardImages", on)}
                        />
                        <Toggle
                          id="computer-clipboard-files"
                          label="Sync Files and Folders"
                          detail="Share copied files (multiple files or folders are zipped automatically)."
                          checked={s().clipboardFiles}
                          onChange={(on) => toggle("clipboardFiles", "clipboardFiles", on)}
                        />
                        <div class="settings-switch" id={anchorId("computer-clipboard-size")}>
                          <span class="settings-switch-text">
                            Maximum Item Size
                            <small>Applies to both outgoing and incoming images and files.</small>
                          </span>
                          <select
                            class="field settings-select"
                            aria-label="Maximum clipboard item size"
                            value={String(s().clipboardMaxMb)}
                            onChange={(e) => setClipboardMaxMb(Number(e.currentTarget.value))}
                          >
                            <option value="1">1 MB</option>
                            <option value="5">5 MB</option>
                            <option value="10">10 MB</option>
                            <option value="20">20 MB</option>
                          </select>
                        </div>
                        <div class="settings-switch" id={anchorId("computer-clipboard-folder")}>
                          <span class="settings-switch-text">
                            Download Folder
                            <small>{s().clipboardDownloadDir ?? "Downloads (default)"}</small>
                          </span>
                          <div style={{ display: "flex", gap: "8px" }}>
                            <button class="button secondary" onClick={chooseClipboardDownloadDir}>
                              Choose…
                            </button>
                            <Show when={s().clipboardDownloadDir}>
                              <button class="button secondary" onClick={() => setClipboardDownloadDir(null)}>
                                Reset
                              </button>
                            </Show>
                          </div>
                        </div>
                      </Show>
                      <div class="settings-switch settings-stacked" id={anchorId("computer-clipboard-recent")}>
                        <div class="clipboard-recent-head">
                          <span class="settings-switch-text">
                            Recent Clipboard
                            <small>Recently received items from your other devices are kept here so back-to-back copies aren't lost.</small>
                          </span>
                          <Show when={(clipStatus()?.recent.length ?? 0) > 0}>
                            <button class="button secondary" onClick={() => void clearRecentItems()}>
                              Clear
                            </button>
                          </Show>
                        </div>
                        <Show
                          when={(clipStatus()?.recent.length ?? 0) > 0}
                          fallback={<small class="clipboard-recent-empty">No recent received items yet.</small>}
                        >
                          <div class="clipboard-recent-list">
                            <For each={clipStatus()!.recent}>
                              {(item) => (
                                <div class="clipboard-recent-row">
                                  <span class="settings-switch-text">
                                    <span class="clipboard-recent-preview">{item.preview}</span>
                                    <small>
                                      {[
                                        item.kind === "image" ? "Image" : item.kind === "file" ? "File" : "Text",
                                        item.deviceName ? `from ${item.deviceName}` : null,
                                        listTime(item.receivedAt),
                                      ]
                                        .filter(Boolean)
                                        .join(" · ")}
                                    </small>
                                  </span>
                                  <div class="settings-buttons">
                                    <button class="button secondary" onClick={() => void copyRecentItem(item.id)}>
                                      Copy
                                    </button>
                                    <Show when={item.kind === "image" || item.kind === "file"}>
                                      <button class="button secondary" onClick={() => void saveRecentItem(item.id)}>
                                        Save
                                      </button>
                                    </Show>
                                  </div>
                                </div>
                              )}
                            </For>
                          </div>
                        </Show>
                      </div>
                      <Toggle
                        id="computer-calls"
                        label="Calls on My Other Devices"
                        detail={
                          s().callRelay
                            ? "On: a call ringing on your other phone shows here, then missed. Turn it on in omnia on that phone too."
                            : "Off: calls on your other phone don't show here."
                        }
                        checked={s().callRelay}
                        onChange={(on) => toggle("callRelay", "callRelay", on)}
                      />
                      <Toggle
                        id="computer-tray"
                        label={closeToTrayLabel()}
                        detail={closeToTrayDetail(s().hasTray)}
                        checked={s().closeToTray}
                        onChange={(on) => toggle("closeToTray", "closeToTray", on)}
                      />
                    </div>
                  </section>
                </Match>
                <Match when={section() === "account"}>
                  <section>
                    <div class="settings-group">
                      <ProfileHero onError={setError} />
                      <div class="settings-switch" id={anchorId("account-signout")}>
                        <span class="settings-switch-text">
                          Sign Out of omnia Here
                          <small>Your chats stay on omnia's server and your other devices.</small>
                        </span>
                        <button class="button secondary danger-text" onClick={signOut}>
                          Sign out
                        </button>
                      </div>
                    </div>
                  </section>
                  <SessionsSettings onError={setError} />
                  <BlockedSettings onError={setError} />
                </Match>
                <Match when={section() === "about"}>
                  <section>
                    <div class="settings-group">
                      <div class="settings-switch" id={anchorId("about-version")}>
                        <span class="settings-switch-text">
                          omnia {app()?.version ?? ""}
                          <small>Free software under the GNU AGPL 3.0: anyone with a build can get its source.</small>
                        </span>
                        <button
                          class="button secondary"
                          id={anchorId("about-source")}
                          disabled={!app()}
                          onClick={() => app() && openUrl(app()!.source).catch((x) => setError(errorText(x)))}
                        >
                          Source code
                        </button>
                      </div>
                      <div class="settings-switch" id={anchorId("about-updates")}>
                        <span class="settings-switch-text">
                          Updates
                          <small>{updateText()}</small>
                        </span>
                        <button
                          class="button secondary"
                          disabled={updateState().kind === "checking" || updateState().kind === "installing"}
                          onClick={updateAction}
                        >
                          {updateButton()}
                        </button>
                      </div>
                      <div class="settings-switch" id={anchorId("about-report")}>
                        <span class="settings-switch-text">
                          Report a Problem
                          <small>Sends the recent logs to omnia's server only.</small>
                        </span>
                        <button class="button secondary" onClick={() => openBugReport()}>
                          Report…
                        </button>
                      </div>
                    </div>
                  </section>
                </Match>
              </Switch>
              <Show when={error()}>
                <p class="error">{error()}</p>
              </Show>
            </div>
          )}
        </Show>
      </main>
    </div>
  );
}

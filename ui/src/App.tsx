import { Match, Show, Switch, createSignal, onCleanup, onMount } from "solid-js";
import { core, errorText, onCoreEvent } from "./lib/core";
import { handleCoreEvent, session, signedIn, signedOut } from "./lib/session";
import { RestoreFailed, SignIn } from "./screens/SignIn";
import { Inbox } from "./screens/Inbox";
import logo from "./assets/omnia-logo.png";
import { setAppearance, setTheme, watchSystemTheme } from "./lib/appearance";
import { applyLayoutStyle } from "./lib/layoutStyle";
import { loadThemeLibrary } from "./lib/themes";
import { report } from "./lib/bugReport";
import { BugReport } from "./components/BugReport";
import { listen } from "@tauri-apps/api/event";
import { isMac } from "./lib/platform";
import { applyUiZoom, savedUiZoom, zoomUi, type ZoomAction } from "./lib/uiZoom";

export function App() {
  // Listen before restoring, so the first sync and room list events aren't missed.
  const listening = onCoreEvent(handleCoreEvent);
  onCleanup(() => listening.then((unlisten) => unlisten()));
  // A saved session that couldn't be opened. Not the sign-in screen: signing in again makes a new device, which
  // has to be verified again.
  const [restoreError, setRestoreError] = createSignal<string | null>(null);

  async function restore() {
    setRestoreError(null);
    try {
      const user = await core.restoreSession();
      if (user) {
        signedIn(user);
        // After a reload the session was already running: get its chat list and settings again.
        core.resendState().catch(() => {});
      } else signedOut();
    } catch (e) {
      console.warn("Couldn't restore the session", e);
      setRestoreError(errorText(e));
    }
  }

  // macOS: native overlay scrollbars and the title bar drawn into the page (`.macos` in the CSS), before the first paint.
  document.documentElement.classList.toggle("macos", isMac());

  // The window's zoom: the saved one, and View → Zoom In/Out/Actual Size from macOS's menu bar.
  if (savedUiZoom() !== 1) void applyUiZoom(savedUiZoom());
  if (!(import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1")) {
    const unlistenZoom = listen<string>("menu-action", (e) => {
      if (e.payload === "zoom-in" || e.payload === "zoom-out" || e.payload === "zoom-reset") void zoomUi(e.payload as ZoomAction);
    });
    onCleanup(() => void unlistenZoom.then((stop) => stop()));
  }

  onMount(async () => {
    // This computer's colours and theme, before anything shows.
    watchSystemTheme();
    applyLayoutStyle();
    await Promise.all([
      core.appearance().then(setAppearance, () => {}),
      loadThemeLibrary(),
      core.desktopSettings().then((s) => {
        setTheme(s.theme);
        // Windows 11's Mica shows behind the rail of views (app/src/desktop.rs `apply_mica`), and macOS's sidebar
        // vibrancy likewise.
        document.documentElement.classList.toggle("mica", s.mica);
        document.documentElement.classList.toggle("vibrancy", Boolean(s.vibrancy));
      }, () => {}),
    ]);
    await listening;
    await restore();
  });

  return (
    <>
    {/* macOS: something to move the window by on the screens that have no header (hidden elsewhere, base.css). */}
    <Show when={isMac() && session.screen() !== "inbox"}>
      <div class="mac-titlebar" data-tauri-drag-region="" />
    </Show>
    <Switch>
      <Match when={restoreError()}>
        {(error) => (
          <RestoreFailed
            error={error()}
            onRetry={restore}
            onSignIn={() => {
              setRestoreError(null);
              signedOut();
            }}
          />
        )}
      </Match>
      <Match when={session.screen() === "starting"}>
        <div class="splash">
          <img class="omnia-logo" src={logo} alt="" />
        </div>
      </Match>
      <Match when={session.screen() === "signIn"}>
        <SignIn />
      </Match>
      <Match when={session.screen() === "inbox"}>
        <Inbox />
      </Match>
    </Switch>
    <Show when={report()} keyed>
      {(state) => <BugReport state={state} />}
    </Show>
    </>
  );
}

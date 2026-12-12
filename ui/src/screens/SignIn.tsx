import { openBugReport } from "../lib/bugReport";
import { Show, createSignal, onMount } from "solid-js";
import { core, errorText } from "../lib/core";
import { signedIn } from "../lib/session";
import logo from "../assets/omnia-logo.png";
import "./SignIn.css";

export function SignIn() {
  const [homeserver, setHomeserver] = createSignal("");
  const [user, setUser] = createSignal("");
  const [password, setPassword] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  onMount(() => {
    core
      .appInfo()
      .then((info) => {
        if (info.homeserver && !homeserver()) setHomeserver(info.homeserver);
      })
      .catch(() => {});
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy()) return;
    setBusy(true);
    setError(null);
    try {
      signedIn(await core.login(user(), password(), homeserver().trim() || undefined));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <main class="sign-in">
      <form class="sign-in-card" onSubmit={submit}>
        <img class="omnia-logo" src={logo} alt="" />
        <div class="wordmark">omnia</div>
        <p class="sign-in-hint">Sign in with your omnia account.</p>
        <label>
          <span>Homeserver</span>
          <input
            class="field"
            type="url"
            autocomplete="url"
            spellcheck={false}
            placeholder="https://homeserver.example:8448"
            value={homeserver()}
            onInput={(e) => setHomeserver(e.currentTarget.value)}
          />
        </label>
        <label>
          <span>Username</span>
          <input
            class="field"
            autofocus
            autocomplete="username"
            spellcheck={false}
            placeholder="name"
            value={user()}
            onInput={(e) => setUser(e.currentTarget.value)}
          />
        </label>
        <label>
          <span>Password</span>
          <input
            class="field"
            type="password"
            autocomplete="current-password"
            value={password()}
            onInput={(e) => setPassword(e.currentTarget.value)}
          />
        </label>
        <Show when={error()}>
          <p class="error" role="alert">
            {error()}
          </p>
        </Show>
        <button class="button" type="submit" disabled={busy() || !homeserver().trim() || !user().trim() || !password()}>
          {busy() ? "Signing in…" : "Sign in"}
        </button>
      </form>
    </main>
  );
}

/** The saved session couldn't be opened. Trying again keeps this computer's device (and its verification). */
export function RestoreFailed(props: { error: string; onRetry: () => Promise<void>; onSignIn: () => void }) {
  const [busy, setBusy] = createSignal(false);

  async function retry() {
    setBusy(true);
    try {
      await props.onRetry();
    } finally {
      setBusy(false);
    }
  }

  return (
    <main class="sign-in">
      <div class="sign-in-card">
        <div class="wordmark">omnia</div>
        <p class="sign-in-hint">omnia couldn't open your session on this computer.</p>
        <p class="error selectable" role="alert">
          {props.error}
        </p>
        <button class="button" onClick={retry} disabled={busy()}>
          {busy() ? "Trying…" : "Try again"}
        </button>
        <button class="button quiet" onClick={props.onSignIn} disabled={busy()}>
          Sign in again
        </button>
        <button class="button quiet" onClick={() => openBugReport()}>
          Report a problem
        </button>
      </div>
    </main>
  );
}
